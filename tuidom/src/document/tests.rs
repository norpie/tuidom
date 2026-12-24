use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::TuidomError;
use crate::animation::{
    AnimatableProperty, Easing, KeyframeAnimation, TransitionConfig, TransitionProperty,
};
use crate::canvas::{CanvasBuffer, CanvasStyle};
use crate::document::selection::SelectionState;
use crate::event::{
    DragPhase, EventPhase, FocusEventRelation, FocusKeys, KeyCode, KeyEvent, KeyModifiers,
    ListenerHandle, MouseButton, MouseEvent, ResizeEvent, WheelEvent,
};
use crate::headless::{HeadlessRuntime, ScreenCell, ScreenColor, ScreenImageCell};
use crate::image::{
    HalfBlockImage, ImageData, ImageDrawing, ImageFit, ImageFitting, ImageProtocol, NumberedImage,
};
use crate::node::{LayoutRect, NodeKindView, NodeLayout, ScrollOffset};
use crate::paint_order::paint_order;
use crate::performance::{PerformanceDetail, count_allocations};
use crate::render::grid::ClipRect;
use crate::runtime_event::{RuntimeEvent, RuntimeEventState, process_runtime_event};
use crate::style::{
    Adaptive, AlignContent, AlignItems, AlignSelf, AnchorAxis, AnchorEdge, Anchored, Border,
    BorderCharset, Color, CursorShape, Display, EdgeInsets, FlexDirection, FlexGap, FlexWrap,
    Length, Overflow, PlacementTarget, Position, ResolvedColor, ScrollbarShow, Sides, Style,
    StyleValue, TextWrap,
};
use crate::terminal::{Multiplexer, MultiplexerKind, PixelSize, TerminalInfo};
use crate::virtualize::Virtualizer;

#[test]
fn create_nodes() {
    let doc = Document::new();
    let box_id = doc.create_box();
    let text_id = doc.create_text("hello");

    let box_view = doc.node(box_id).unwrap();
    let text_view = doc.node(text_id).unwrap();

    assert!(matches!(box_view.kind, NodeKindView::Box));
    assert!(matches!(text_view.kind, NodeKindView::Text { .. }));

    assert!(doc.node(NodeId::new(999)).is_none());
}

#[test]
fn text_and_frames_views_share_their_content() {
    let doc = Document::new();
    let text = doc.create_text("shared content");
    let frames = doc.create_frames(["one", "two"], Duration::from_millis(100));
    let now = doc.now();

    let mut allocations = None;
    let views = count_allocations(&mut allocations, || {
        (doc.kind_view(text, now), doc.kind_view(frames, now))
    });
    assert!(matches!(views.0, Some(NodeKindView::Text { .. })));
    assert!(matches!(views.1, Some(NodeKindView::Frames { .. })));
    assert_eq!(allocations.unwrap().count, 0);
}

#[test]
fn text_content_api_sets_text_and_rejects_other_nodes() {
    let doc = Document::new();
    let text = doc.create_text("hello");
    let box_id = doc.create_box();

    doc.set_text_content(text, "updated").unwrap();
    let view = doc.node(text).unwrap();
    assert!(matches!(view.kind, NodeKindView::Text { content, .. } if &*content == "updated"));

    assert_eq!(
        doc.set_text_content(box_id, "nope").unwrap_err(),
        TuidomError::NodeNotText { id: box_id }
    );
}

#[tokio::test]
async fn set_text_content_with_unchanged_content_does_not_notify_render() {
    let doc = Document::new();
    let text = doc.create_text("hello");

    // A real change notifies; awaiting it also drains the stored permit.
    let notified = doc.inner.notify.notified();
    doc.set_text_content(text, "updated").unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.set_text_content(text, "updated").unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .is_err()
    );

    let view = doc.node(text).unwrap();
    assert!(matches!(view.kind, NodeKindView::Text { content, .. } if &*content == "updated"));
}

fn canvas_buffer(width: u16, height: u16, text: &str) -> CanvasBuffer {
    let mut buffer = CanvasBuffer::new(width, height);
    buffer.text(0, 0, text, CanvasStyle::default());
    buffer
}

#[tokio::test]
async fn set_canvas_with_an_unchanged_buffer_does_not_notify_render() {
    let doc = Document::new();
    let canvas = doc.create_canvas();

    let notified = doc.inner.notify.notified();
    doc.set_canvas(canvas, canvas_buffer(3, 1, "abc")).unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.set_canvas(canvas, canvas_buffer(3, 1, "abc")).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .is_err()
    );

    let view = doc.node(canvas).unwrap();
    assert!(
        matches!(view.kind, NodeKindView::Canvas { buffer } if buffer.get(1, 0).unwrap().0 == "b")
    );
}

#[test]
fn set_canvas_on_another_kind_of_node_errors() {
    let doc = Document::new();
    let text = doc.create_text("a");
    assert_eq!(
        doc.set_canvas(text, CanvasBuffer::new(1, 1)).unwrap_err(),
        TuidomError::NodeNotCanvas { id: text }
    );
}

#[test]
fn a_canvas_measures_as_its_buffer_on_unset_axes() {
    let doc = Document::new();
    let canvas = doc.create_canvas();
    let mut style = Style::new();
    style.align_self(AlignSelf::FlexStart);
    style.padding(EdgeInsets::all(1));
    doc.set_style(canvas, &style).unwrap();
    doc.append_child(doc.root(), canvas).unwrap();
    let rect = |doc: &Document| doc.node(canvas).unwrap().layout.unwrap().rect;

    doc.set_canvas(canvas, CanvasBuffer::new(4, 2)).unwrap();
    doc.compute_layout(20, 10).unwrap();
    assert_eq!((rect(&doc).width, rect(&doc).height), (6, 4));

    // Same size, new content: nothing for layout to redo.
    doc.set_canvas(canvas, canvas_buffer(4, 2, "ab")).unwrap();
    assert!(!lock::mutex(&doc.inner.layout).needs_compute(20, 10));

    doc.set_canvas(canvas, CanvasBuffer::new(5, 3)).unwrap();
    doc.compute_layout(20, 10).unwrap();
    assert_eq!((rect(&doc).width, rect(&doc).height), (7, 5));

    doc.update_style(canvas, |style| style.width(Length::Cells(9)))
        .unwrap();
    doc.compute_layout(20, 10).unwrap();
    assert_eq!((rect(&doc).width, rect(&doc).height), (9, 5));
}

#[test]
fn a_canvas_can_shrink_below_its_buffer() {
    let doc = Document::new();
    let canvas = doc.create_canvas();
    doc.set_canvas(canvas, CanvasBuffer::new(6, 1)).unwrap();
    doc.append_child(doc.root(), canvas).unwrap();
    let width = |doc: &Document| doc.node(canvas).unwrap().layout.unwrap().rect.width;

    doc.compute_layout(4, 1).unwrap();
    assert_eq!(width(&doc), 4);

    doc.update_style(canvas, |style| style.flex_shrink(0.0))
        .unwrap();
    doc.compute_layout(4, 1).unwrap();
    assert_eq!(width(&doc), 6);
}

fn solid_image(width: u32, height: u32) -> Arc<ImageData> {
    Arc::new(
        ImageData::from_rgba(
            width,
            height,
            vec![255; width as usize * height as usize * 4],
        )
        .unwrap(),
    )
}

fn with_cell_pixels(cell_width: u16, cell_height: u16) -> TerminalInfo {
    TerminalInfo {
        pixel_size: Some(PixelSize {
            width: cell_width * 20,
            height: cell_height * 10,
            cell_width,
            cell_height,
        }),
        ..TerminalInfo::default()
    }
}

/// An image node at the root's top left, sized by nothing but its image unless `style` says.
fn image_at_start(doc: &Document, style: impl FnOnce(&mut Style)) -> NodeId {
    let image = doc.create_image();
    let mut node_style = Style::new();
    node_style.align_self(AlignSelf::FlexStart);
    node_style.flex_shrink(0.0);
    style(&mut node_style);
    doc.set_style(image, &node_style).unwrap();
    doc.append_child(doc.root(), image).unwrap();
    image
}

fn size_of(doc: &Document, node: NodeId) -> (u16, u16) {
    let rect = doc.node(node).unwrap().layout.unwrap().rect;
    (rect.width, rect.height)
}

#[test]
fn an_image_node_starts_empty_and_takes_no_children() {
    let doc = Document::new();
    let image = doc.create_image();
    assert!(matches!(
        doc.node(image).unwrap().kind,
        NodeKindView::Image { data, fit: ImageFit::Contain } if data.width() == 0 && data.height() == 0
    ));

    let child = doc.create_box();
    assert_eq!(
        doc.append_child(image, child).unwrap_err(),
        TuidomError::NodeCannotHaveChildren { id: image }
    );

    doc.set_image_fit(image, ImageFit::Cover).unwrap();
    assert!(matches!(
        doc.node(image).unwrap().kind,
        NodeKindView::Image {
            fit: ImageFit::Cover,
            ..
        }
    ));
}

#[test]
fn image_setters_on_another_kind_of_node_error() {
    let doc = Document::new();
    let text = doc.create_text("a");
    assert_eq!(
        doc.set_image(text, solid_image(1, 1)).unwrap_err(),
        TuidomError::NodeNotImage { id: text }
    );
    assert_eq!(
        doc.set_image_fit(text, ImageFit::Fill).unwrap_err(),
        TuidomError::NodeNotImage { id: text }
    );
}

#[tokio::test]
async fn setting_the_same_image_again_does_not_notify_render() {
    let doc = Document::new();
    let image = doc.create_image();
    let data = solid_image(2, 2);

    let notified = doc.inner.notify.notified();
    doc.set_image(image, data.clone()).unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.set_image(image, data).unwrap();
    doc.set_image_fit(image, ImageFit::Contain).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .is_err()
    );
}

#[test]
fn an_image_measures_as_its_pixels_over_the_cell_size() {
    let doc = Document::new();
    let image = image_at_start(&doc, |_| {});
    doc.set_image(image, solid_image(80, 64)).unwrap();
    doc.compute_layout(40, 20).unwrap();
    assert_eq!(size_of(&doc, image), (10, 4), "assumed 8 by 16 cells");

    // Same size, new pixels: nothing for layout to redo.
    doc.set_image(image, solid_image(80, 64)).unwrap();
    assert!(!lock::mutex(&doc.inner.layout).needs_compute(40, 20));

    let mut runtime = HeadlessRuntime::new(doc.clone(), 40, 20);
    runtime.set_terminal_info(with_cell_pixels(10, 20));
    runtime.render().unwrap();
    assert_eq!(size_of(&doc, image), (8, 4), "a partial cell rounds up");
}

#[test]
fn an_image_with_one_axis_set_keeps_its_aspect_ratio() {
    let doc = Document::new();
    let wide = image_at_start(&doc, |style| {
        style.width(Length::Cells(20));
    });
    let tall = image_at_start(&doc, |style| {
        style.height(Length::Cells(2));
    });
    let both = image_at_start(&doc, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(3));
    });
    for node in [wide, tall, both] {
        doc.set_image(node, solid_image(80, 64)).unwrap();
    }
    doc.compute_layout(60, 20).unwrap();

    assert_eq!(size_of(&doc, wide), (20, 8));
    assert_eq!(size_of(&doc, tall), (5, 2));
    assert_eq!(size_of(&doc, both), (3, 3));
}

#[test]
fn an_image_can_shrink_or_stretch_without_changing_its_other_axis() {
    let doc = Document::new();
    let image = doc.create_image();
    doc.append_child(doc.root(), image).unwrap();
    doc.set_image(image, solid_image(80, 64)).unwrap();

    doc.compute_layout(6, 20).unwrap();
    assert_eq!(
        size_of(&doc, image),
        (10, 20),
        "kept across, stretched down"
    );

    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    doc.set_style(doc.root(), &column).unwrap();
    doc.compute_layout(30, 3).unwrap();
    assert_eq!(size_of(&doc, image), (30, 4), "stretched across, kept down");

    doc.update_style(image, |s| s.flex_shrink(1.0)).unwrap();
    doc.compute_layout(30, 3).unwrap();
    assert_eq!(
        size_of(&doc, image),
        (30, 3),
        "stretched across, shrunk down"
    );

    doc.set_style(doc.root(), &Style::new()).unwrap();
    doc.compute_layout(6, 20).unwrap();
    assert_eq!(
        size_of(&doc, image),
        (6, 20),
        "shrunk across, stretched down"
    );
}

fn pixels(width: u32, height: u32, pixels: &[[u8; 4]]) -> Arc<ImageData> {
    Arc::new(ImageData::from_rgba(width, height, pixels.concat()).unwrap())
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

fn screen([r, g, b, _]: [u8; 4]) -> Option<ScreenColor> {
    Some(ScreenColor::from_rgb(r, g, b))
}

/// A headless runtime drawing images with half-blocks.
fn half_block_runtime(doc: &Document, width: u16, height: u16) -> HeadlessRuntime {
    doc.set_image_protocol(ImageProtocol::HalfBlock);
    HeadlessRuntime::new(doc.clone(), width, height)
}

fn glyph_and_colors(
    runtime: &HeadlessRuntime,
    x: i32,
    y: i32,
) -> (String, Option<ScreenColor>, Option<ScreenColor>) {
    let cell = runtime.cell(x, y).unwrap();
    (cell.text, cell.fg, cell.bg)
}

#[test]
fn a_half_block_image_draws_two_pixels_to_a_cell() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
        style.height(Length::Cells(1));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, pixels(2, 2, &[RED, GREEN, BLUE, WHITE]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 3, 1);
    runtime.render().unwrap();

    assert_eq!(
        glyph_and_colors(&runtime, 0, 0),
        ("▀".into(), screen(RED), screen(BLUE))
    );
    assert_eq!(
        glyph_and_colors(&runtime, 1, 0),
        ("▀".into(), screen(GREEN), screen(WHITE))
    );
}

#[test]
fn a_contained_image_leaves_the_node_background_around_it() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(4));
        style.height(Length::Cells(1));
        style.background(Color::black());
    });
    doc.set_image(image, pixels(2, 2, &[RED, GREEN, BLUE, WHITE]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 4, 1);
    runtime.render().unwrap();

    assert_eq!(row_text(&runtime, 0, 4), " ▀▀ ");
    assert_eq!(
        glyph_and_colors(&runtime, 1, 0),
        ("▀".into(), screen(RED), screen(BLUE))
    );
    for x in [0, 3] {
        assert_eq!(runtime.cell(x, 0).unwrap().bg, screen([0, 0, 0, 255]));
    }
}

#[test]
fn a_transparent_half_shows_what_is_behind_it() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.background(Color::black());
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.update_style(image, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(1));
    })
    .unwrap();
    doc.set_image(image, pixels(3, 2, &[CLEAR, RED, CLEAR, RED, CLEAR, CLEAR]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 3, 1);
    runtime.render().unwrap();

    let black = screen([0, 0, 0, 255]);
    assert_eq!(
        glyph_and_colors(&runtime, 0, 0),
        ("▄".into(), screen(RED), black)
    );
    assert_eq!(
        glyph_and_colors(&runtime, 1, 0),
        ("▀".into(), screen(RED), black)
    );
    assert_eq!(glyph_and_colors(&runtime, 2, 0).0, " ");
}

#[test]
fn a_covering_image_shows_its_centered_crop() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(1));
        style.height(Length::Cells(1));
    });
    doc.set_image_fit(image, ImageFit::Cover).unwrap();
    doc.set_image(image, pixels(1, 4, &[RED, GREEN, BLUE, WHITE]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 1, 1);
    runtime.render().unwrap();

    assert_eq!(
        glyph_and_colors(&runtime, 0, 0),
        ("▀".into(), screen(GREEN), screen(BLUE))
    );
}

#[test]
fn a_scrolled_image_shows_only_what_the_viewport_does() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.height(Length::Cells(1));
    style.width(Length::Cells(3));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let image = doc.create_image();
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style.width(Length::Cells(1));
    style.height(Length::Cells(2));
    doc.set_style(image, &style).unwrap();
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, pixels(1, 4, &[RED, GREEN, BLUE, WHITE]))
        .unwrap();
    doc.append_child(container, image).unwrap();

    let mut runtime = half_block_runtime(&doc, 3, 2);
    runtime.render().unwrap();
    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();

    assert_eq!(
        glyph_and_colors(&runtime, 0, 0),
        ("▀".into(), screen(BLUE), screen(WHITE))
    );
    assert_eq!(glyph_and_colors(&runtime, 0, 1).0, " ");
}

#[test]
fn a_sibling_with_a_higher_z_index_draws_over_an_image() {
    let doc = Document::new();
    let overlay = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 1, y: 0 });
    style.z_index(1);
    doc.set_style(overlay, &style).unwrap();
    let text = doc.create_text("X");
    doc.append_child(overlay, text).unwrap();
    doc.append_child(doc.root(), overlay).unwrap();

    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(1));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, pixels(3, 2, &[RED, RED, RED, BLUE, BLUE, BLUE]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 3, 1);
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 3), "▀X▀");
}

#[test]
fn half_block_cells_are_reused_until_the_image_or_its_size_changes() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
    });
    doc.set_image(image, pixels(2, 2, &[RED, GREEN, BLUE, WHITE]))
        .unwrap();
    let mut runtime = half_block_runtime(&doc, 4, 2);
    let cells = |doc: &Document| {
        lock::mutex(&doc.inner.half_block_images)
            .get(&image)
            .map(|entry| entry.cells().clone())
            .unwrap()
    };

    runtime.render().unwrap();
    let first = cells(&doc);
    doc.update_style(image, |style| style.background(Color::black()))
        .unwrap();
    runtime.render().unwrap();
    assert!(Arc::ptr_eq(&first, &cells(&doc)));

    doc.update_style(image, |style| style.width(Length::Cells(4)))
        .unwrap();
    runtime.render().unwrap();
    assert!(!Arc::ptr_eq(&first, &cells(&doc)));

    doc.remove_node(image).unwrap();
    runtime.render().unwrap();
    assert!(lock::mutex(&doc.inner.half_block_images).is_empty());
}

/// A headless runtime drawing images as kitty placeholders.
fn placeholder_runtime(doc: &Document, width: u16, height: u16) -> HeadlessRuntime {
    doc.set_image_protocol(ImageProtocol::Kitty);
    HeadlessRuntime::new(doc.clone(), width, height)
}

fn placeholder_text(row: u16, column: u16) -> String {
    crate::image::placeholder::placeholder(row, column).unwrap()
}

fn shown_id(doc: &Document, node: NodeId) -> u32 {
    lock::mutex(&doc.inner.image_ids).0.get(&node).unwrap().id
}

fn id_screen_color(id: u32) -> Option<ScreenColor> {
    let [_, r, g, b] = id.to_be_bytes();
    Some(ScreenColor::from_rgb(r, g, b))
}

#[test]
fn a_placeholder_image_numbers_each_cell_and_colors_it_with_its_id() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
        style.height(Length::Cells(2));
        style.opacity(0.5);
        style.bold(true);
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(4, 4)).unwrap();
    // An id whose color is far from black, so blending it toward the background would show.
    lock::mutex(&doc.inner.image_ids).1 = 0x0080_C0FF;
    let mut runtime = placeholder_runtime(&doc, 3, 2);
    runtime.render().unwrap();

    let id = shown_id(&doc, image);
    assert_eq!(id, 0x0080_C100);
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let cell = runtime.cell(x, y).unwrap();
        assert_eq!(cell.text, placeholder_text(y as u16, x as u16));
        assert_eq!(cell.fg, id_screen_color(id), "opacity leaves the id alone");
        assert!(!cell.bold);
    }
    assert_eq!(runtime.cell(2, 0).unwrap().text, " ");
}

#[test]
fn a_contained_placeholder_image_starts_numbering_at_its_own_corner() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(4));
        style.height(Length::Cells(1));
    });
    doc.set_image(image, solid_image(16, 16)).unwrap();
    let mut runtime = placeholder_runtime(&doc, 4, 1);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, " ");
    assert_eq!(runtime.cell(1, 0).unwrap().text, placeholder_text(0, 0));
    assert_eq!(runtime.cell(2, 0).unwrap().text, placeholder_text(0, 1));
    assert_eq!(runtime.cell(3, 0).unwrap().text, " ");
}

#[test]
fn a_scrolled_placeholder_image_keeps_its_row_numbers() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.height(Length::Cells(2));
    style.width(Length::Cells(3));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let image = doc.create_image();
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style.width(Length::Cells(1));
    style.height(Length::Cells(4));
    doc.set_style(image, &style).unwrap();
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(1, 4)).unwrap();
    doc.append_child(container, image).unwrap();

    let mut runtime = placeholder_runtime(&doc, 3, 3);
    runtime.render().unwrap();
    doc.scroll_to(container, 0, 2).unwrap();
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, placeholder_text(2, 0));
    assert_eq!(runtime.cell(0, 1).unwrap().text, placeholder_text(3, 0));
    assert_eq!(runtime.cell(0, 2).unwrap().text, " ");
}

#[test]
fn a_sibling_with_a_higher_z_index_draws_over_placeholder_cells() {
    let doc = Document::new();
    let overlay = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 1, y: 0 });
    style.z_index(1);
    doc.set_style(overlay, &style).unwrap();
    let text = doc.create_text("X");
    doc.append_child(overlay, text).unwrap();
    doc.append_child(doc.root(), overlay).unwrap();

    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(1));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(3, 2)).unwrap();
    let mut runtime = placeholder_runtime(&doc, 3, 1);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, placeholder_text(0, 0));
    assert_eq!(runtime.cell(1, 0).unwrap().text, "X");
    assert_eq!(runtime.cell(2, 0).unwrap().text, placeholder_text(0, 2));
}

#[test]
fn a_new_image_gets_a_new_id_and_a_removed_node_drops_its_own() {
    let doc = Document::new();
    let image = image_at_start(&doc, |_| {});
    let data = solid_image(8, 16);
    doc.set_image(image, data.clone()).unwrap();
    let mut runtime = placeholder_runtime(&doc, 2, 1);
    runtime.render().unwrap();
    let first = shown_id(&doc, image);

    doc.update_style(image, |style| style.background(Color::black()))
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(shown_id(&doc, image), first);

    doc.set_image(image, solid_image(8, 16)).unwrap();
    runtime.render().unwrap();
    let second = shown_id(&doc, image);
    assert_ne!(second, first);
    assert_eq!(runtime.cell(0, 0).unwrap().fg, id_screen_color(second));

    doc.remove_node(image).unwrap();
    assert!(lock::mutex(&doc.inner.image_ids).0.is_empty());
}

/// A kitty graphics command from flushed output: its keys and its payload.
#[derive(Debug)]
struct GraphicsCommand {
    keys: HashMap<String, String>,
    payload: String,
}

/// Every kitty graphics command in `bytes`, unwrapping tmux passthrough.
fn graphics_commands(bytes: &[u8]) -> Vec<GraphicsCommand> {
    let text = String::from_utf8_lossy(bytes)
        .replace("\x1bPtmux;", "")
        .replace("\x1b\x1b", "\x1b");
    text.split("\x1b_G")
        .skip(1)
        .map(|rest| {
            let body = &rest[..rest.find("\x1b\\").unwrap()];
            let (keys, payload) = body.split_once(';').unwrap_or((body, ""));
            GraphicsCommand {
                keys: keys
                    .split(',')
                    .map(|pair| {
                        let (key, value) = pair.split_once('=').unwrap();
                        (key.to_string(), value.to_string())
                    })
                    .collect(),
                payload: payload.to_string(),
            }
        })
        .collect()
}

fn decode_upload(commands: &[GraphicsCommand]) -> Vec<u8> {
    use std::io::Read;

    let encoded: String = commands
        .iter()
        .map(|command| command.payload.as_str())
        .collect();
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut compressed = Vec::new();
    for group in encoded.as_bytes().chunks(4) {
        let values: Vec<u32> = group
            .iter()
            .filter(|&&byte| byte != b'=')
            .map(|&byte| alphabet.find(char::from(byte)).unwrap() as u32)
            .collect();
        let bits =
            values.iter().fold(0u32, |bits, value| bits << 6 | value) << (6 * (4 - values.len()));
        compressed.extend_from_slice(&bits.to_be_bytes()[1..values.len()]);
    }
    let mut pixels = Vec::new();
    flate2::read::ZlibDecoder::new(compressed.as_slice())
        .read_to_end(&mut pixels)
        .unwrap();
    pixels
}

fn deleted_ids(commands: &[GraphicsCommand]) -> Vec<u32> {
    commands
        .iter()
        .filter(|command| command.keys.get("a").map(String::as_str) == Some("d"))
        .map(|command| command.keys["i"].parse().unwrap())
        .collect()
}

fn uploaded_ids(commands: &[GraphicsCommand]) -> Vec<u32> {
    commands
        .iter()
        .filter(|command| command.keys.get("a").map(String::as_str) == Some("T"))
        .map(|command| command.keys["i"].parse().unwrap())
        .collect()
}

/// A kitty-drawn image filling `columns` by `rows` cells at the root's top left.
fn image_cell(runtime: &HeadlessRuntime, x: i32, y: i32) -> Option<ScreenImageCell> {
    runtime.cell(x, y).unwrap().image
}

#[test]
fn sixel_and_iterm2_images_are_numbered_marker_cells_over_their_background() {
    for protocol in [ImageProtocol::Sixel, ImageProtocol::ITerm2] {
        let doc = Document::new();
        let image = image_at_start(&doc, |style| {
            style.width(Length::Cells(2));
            style.height(Length::Cells(2));
            style.background(Color::red());
            style.bold(true);
        });
        doc.set_image_fit(image, ImageFit::Fill).unwrap();
        doc.set_image(image, solid_image(4, 4)).unwrap();
        doc.set_image_protocol(protocol);
        let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 3);
        runtime.render().unwrap();

        let id = shown_id(&doc, image);
        let red = runtime.cell(0, 0).unwrap().bg;
        assert!(red.is_some());
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let cell = runtime.cell(x, y).unwrap();
            assert_eq!(
                cell.image,
                Some(ScreenImageCell {
                    id,
                    column: x as u16,
                    row: y as u16,
                }),
                "{protocol:?}"
            );
            assert_eq!(cell.text, " ");
            assert_eq!(cell.bg, red);
            assert_eq!(cell.fg, None);
            assert!(!cell.bold);
        }
        assert_eq!(image_cell(&runtime, 2, 0), None);
    }
}

#[test]
fn a_contained_marker_image_starts_numbering_at_its_own_corner() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(4));
        style.height(Length::Cells(1));
    });
    doc.set_image(image, solid_image(16, 16)).unwrap();
    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    let columns: Vec<Option<u16>> = (0..4)
        .map(|x| image_cell(&runtime, x, 0).map(|cell| cell.column))
        .collect();
    assert_eq!(columns, [None, Some(0), Some(1), None]);
}

#[test]
fn a_scrolled_marker_image_keeps_its_row_numbers() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.height(Length::Cells(2));
    style.width(Length::Cells(3));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let image = doc.create_image();
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style.width(Length::Cells(1));
    style.height(Length::Cells(4));
    doc.set_style(image, &style).unwrap();
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(1, 4)).unwrap();
    doc.append_child(container, image).unwrap();

    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 3);
    runtime.render().unwrap();
    doc.scroll_to(container, 0, 2).unwrap();
    runtime.render().unwrap();

    let rows: Vec<Option<u16>> = (0..3)
        .map(|y| image_cell(&runtime, 0, y).map(|cell| cell.row))
        .collect();
    assert_eq!(rows, [Some(2), Some(3), None]);
}

#[test]
fn a_sibling_with_a_higher_z_index_replaces_marker_cells() {
    let doc = Document::new();
    let overlay = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 1, y: 0 });
    style.z_index(1);
    doc.set_style(overlay, &style).unwrap();
    let text = doc.create_text("X");
    doc.append_child(overlay, text).unwrap();
    doc.append_child(doc.root(), overlay).unwrap();

    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(1));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(3, 2)).unwrap();
    doc.set_image_protocol(ImageProtocol::ITerm2);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 2);
    runtime.render().unwrap();

    assert_eq!(image_cell(&runtime, 0, 0).map(|cell| cell.column), Some(0));
    let covered = runtime.cell(1, 0).unwrap();
    assert_eq!((covered.text.as_str(), covered.image), ("X", None));
    assert_eq!(image_cell(&runtime, 2, 0).map(|cell| cell.column), Some(2));
}

#[test]
fn the_screens_last_row_of_a_marker_image_is_drawn_as_half_blocks() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
        style.height(Length::Cells(2));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(
        image,
        pixels(2, 4, &[RED, RED, RED, RED, GREEN, GREEN, BLUE, BLUE]),
    )
    .unwrap();
    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 2);
    runtime.render().unwrap();

    for x in 0..2 {
        assert_eq!(image_cell(&runtime, x, 0).map(|cell| cell.row), Some(0));
        let cell = runtime.cell(x, 1).unwrap();
        assert_eq!(cell.image, None);
        assert_eq!(
            (cell.text, cell.fg, cell.bg),
            ("▀".to_string(), screen(GREEN), screen(BLUE))
        );
    }
}

#[test]
fn a_new_fit_or_cell_size_gives_marker_cells_a_new_id() {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(4));
        style.height(Length::Cells(1));
    });
    doc.set_image(image, solid_image(16, 16)).unwrap();
    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 5, 2);
    runtime.render().unwrap();
    let first = shown_id(&doc, image);

    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    runtime.render().unwrap();
    let second = shown_id(&doc, image);
    assert_ne!(second, first);
    assert_eq!(image_cell(&runtime, 0, 0).map(|cell| cell.id), Some(second));

    runtime.set_terminal_info(with_cell_pixels(10, 20));
    runtime.render().unwrap();
    let third = shown_id(&doc, image);
    assert_ne!(third, second);
    assert_eq!(image_cell(&runtime, 0, 0).map(|cell| cell.id), Some(third));
}

#[test]
fn each_marker_image_is_listed_once_with_its_background() {
    let doc = Document::new();
    let first = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
        style.height(Length::Cells(1));
        style.background(Color::white());
    });
    doc.set_image(first, solid_image(16, 16)).unwrap();
    let second = image_at_start(&doc, |style| {
        style.width(Length::Cells(2));
        style.height(Length::Cells(1));
    });
    doc.set_image(second, solid_image(16, 16)).unwrap();
    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 3);
    runtime.render().unwrap();

    let placed = runtime.placed_images();
    let ids: Vec<u32> = placed.iter().map(|image| image.id).collect();
    assert_eq!(ids, [shown_id(&doc, first), shown_id(&doc, second)]);
    assert_eq!(placed[0].background, [255, 255, 255]);
    assert_eq!(placed[0].cell, (8, 16));
    assert!(Arc::ptr_eq(&placed[0].image, &solid_image_of(&doc, first)));
    assert_eq!(placed[0].fitting.width, 2);

    doc.set_image_protocol(ImageProtocol::HalfBlock);
    runtime.render().unwrap();
    assert!(runtime.placed_images().is_empty());
}

fn solid_image_of(doc: &Document, node: NodeId) -> Arc<ImageData> {
    match doc.node(node).unwrap().kind {
        NodeKindView::Image { data, .. } => data,
        _ => panic!("not an image"),
    }
}

/// Each sixel image in `bytes`: the cell it is drawn at and its raster size in pixels.
fn sixel_draws(bytes: &[u8]) -> Vec<(u16, u16, u32, u32)> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    text.match_indices("\x1bP0;1;0q")
        .map(|(index, start)| {
            let before = &text[..index];
            let position = &before[before.rfind("\x1b[").unwrap() + 2..];
            let (row, column) = position.strip_suffix('H').unwrap().split_once(';').unwrap();
            let raster = &text[index + start.len()..];
            let raster = &raster[..raster.find('#').unwrap()];
            let numbers: Vec<u32> = raster
                .trim_start_matches('"')
                .split(';')
                .map(|n| n.parse().unwrap())
                .collect();
            (
                column.parse::<u16>().unwrap() - 1,
                row.parse::<u16>().unwrap() - 1,
                numbers[2],
                numbers[3],
            )
        })
        .collect()
}

/// A 3 by 2 cell image at the top left of a 4 by 3 screen, drawn with sixel on 10 by 18 pixel
/// cells so every crop is whole bands.
fn sixel_scene() -> (Document, NodeId, HeadlessRuntime) {
    let doc = Document::new();
    let image = image_at_start(&doc, |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(2));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(6, 4)).unwrap();
    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 3);
    runtime.set_terminal_info(with_cell_pixels(10, 18));
    (doc, image, runtime)
}

fn text_over(doc: &Document, x: i32, y: i32, text: &str) -> NodeId {
    let overlay = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x, y });
    style.z_index(1);
    doc.set_style(overlay, &style).unwrap();
    let text = doc.create_text(text);
    doc.append_child(overlay, text).unwrap();
    doc.append_child(doc.root(), overlay).unwrap();
    overlay
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Every flushed byte of a fixed series of frames over an image outside tmux: first draw, text
/// over it, a change beside it, the overlay removed, a resize and the image removed.
fn image_series_bytes(protocol: ImageProtocol) -> Vec<u8> {
    let (doc, image, mut runtime) = sixel_scene();
    doc.set_image_protocol(protocol);
    let mut bytes = Vec::new();
    let mut frame = |runtime: &mut HeadlessRuntime| {
        runtime.render_flushed().unwrap();
        bytes.extend_from_slice(runtime.flush_output());
    };
    frame(&mut runtime);
    let overlay = text_over(&doc, 1, 0, "X");
    frame(&mut runtime);
    text_over(&doc, 3, 2, "Z");
    frame(&mut runtime);
    doc.remove_node(overlay).unwrap();
    frame(&mut runtime);
    runtime.resize(5, 3);
    frame(&mut runtime);
    doc.remove_node(image).unwrap();
    frame(&mut runtime);
    bytes
}

#[test]
fn sixel_flush_bytes_outside_tmux_are_pinned() {
    let bytes = image_series_bytes(ImageProtocol::Sixel);
    assert_eq!((bytes.len(), fnv1a64(&bytes)), (798, 0x7b1f7d706d72761e));
}

#[test]
fn iterm2_flush_bytes_outside_tmux_are_pinned() {
    let bytes = image_series_bytes(ImageProtocol::ITerm2);
    assert_eq!((bytes.len(), fnv1a64(&bytes)), (1110, 0x93e815b9faf05329));
}

#[test]
fn a_sixel_image_is_drawn_once_at_its_origin_and_not_again_while_unchanged() {
    let (_doc, _image, mut runtime) = sixel_scene();
    runtime.render_flushed().unwrap();
    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 0, 30, 36)]);

    runtime.render_flushed().unwrap();
    assert_eq!(sixel_draws(runtime.flush_output()), []);
}

#[test]
fn covering_an_image_writes_only_the_cells_over_it() {
    let (doc, _image, mut runtime) = sixel_scene();
    runtime.render_flushed().unwrap();
    text_over(&doc, 1, 0, "X");
    runtime.render_flushed().unwrap();

    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert_eq!(sixel_draws(runtime.flush_output()), []);
    assert!(output.contains('X'), "{output:?}");
}

#[test]
fn uncovering_an_image_redraws_it_then_what_still_covers_it() {
    let (doc, _image, mut runtime) = sixel_scene();
    let first = text_over(&doc, 1, 0, "X");
    text_over(&doc, 2, 1, "Y");
    runtime.render_flushed().unwrap();
    doc.remove_node(first).unwrap();
    runtime.render_flushed().unwrap();

    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 0, 30, 36)]);
    let start = output.find("\x1bP0;1;0q").unwrap();
    let image_end = start + output[start..].find("\x1b\\").unwrap();
    assert!(output[image_end..].contains('Y'), "{output:?}");
    assert!(!output.contains('X'), "{output:?}");
}

#[test]
fn a_scrolled_image_draws_only_its_visible_part() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.height(Length::Cells(2));
    style.width(Length::Cells(3));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let image = doc.create_image();
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style.width(Length::Cells(1));
    style.height(Length::Cells(4));
    doc.set_style(image, &style).unwrap();
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, solid_image(1, 4)).unwrap();
    doc.append_child(container, image).unwrap();

    doc.set_image_protocol(ImageProtocol::Sixel);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 3);
    runtime.set_terminal_info(with_cell_pixels(10, 18));
    runtime.render_flushed().unwrap();
    doc.scroll_to(container, 0, 2).unwrap();
    runtime.render_flushed().unwrap();

    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 0, 10, 36)]);
}

#[test]
fn a_removed_image_is_erased_by_rewriting_its_cells() {
    let (doc, image, mut runtime) = sixel_scene();
    runtime.render_flushed().unwrap();
    doc.remove_node(image).unwrap();
    runtime.render_flushed().unwrap();

    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert_eq!(sixel_draws(runtime.flush_output()), []);
    assert!(output.contains("\x1b[1;1H"), "{output:?}");
}

#[test]
fn an_image_over_another_is_drawn_again_after_the_one_beneath() {
    let (doc, below, mut runtime) = sixel_scene();
    let above = doc.create_image();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 1, y: 1 });
    style.z_index(1);
    style.width(Length::Cells(2));
    style.height(Length::Cells(1));
    doc.set_style(above, &style).unwrap();
    doc.set_image_fit(above, ImageFit::Fill).unwrap();
    doc.set_image(above, solid_image(2, 2)).unwrap();
    doc.append_child(doc.root(), above).unwrap();
    runtime.render_flushed().unwrap();

    doc.set_image(below, solid_image(6, 4)).unwrap();
    runtime.render_flushed().unwrap();
    assert_eq!(
        sixel_draws(runtime.flush_output()),
        [(0, 0, 30, 36), (1, 1, 20, 18)]
    );
}

#[test]
fn inside_tmux_iterm2_images_are_wrapped_and_sixel_is_not() {
    for (protocol, wrapped) in [
        (ImageProtocol::ITerm2, "\x1bPtmux;\x1b\x1b]1337;File="),
        (ImageProtocol::Sixel, "\x1bP0;1;0q"),
    ] {
        let (doc, _image, mut runtime) = sixel_scene();
        doc.set_image_protocol(protocol);
        let mut info = with_cell_pixels(10, 18);
        info.multiplexer = Some(Multiplexer {
            kind: MultiplexerKind::Tmux,
            version: None,
            passthrough: true,
        });
        runtime.set_terminal_info(info);
        runtime.render_flushed().unwrap();

        let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
        assert!(output.contains(wrapped), "{protocol:?}: {output:?}");
        assert_eq!(
            output.contains("\x1bPtmux;"),
            protocol == ImageProtocol::ITerm2
        );
    }
}

fn in_tmux(runtime: &mut HeadlessRuntime) {
    let mut info = with_cell_pixels(10, 18);
    info.multiplexer = Some(Multiplexer {
        kind: MultiplexerKind::Tmux,
        version: None,
        passthrough: true,
    });
    runtime.set_terminal_info(info);
}

fn synchronized(runtime: &HeadlessRuntime) -> (bool, bool) {
    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    (
        output.contains("\x1b[?2026h"),
        output.contains("\x1b[?2026l"),
    )
}

#[test]
fn inside_tmux_frames_with_a_sixel_image_leave_out_the_synchronized_update() {
    let (doc, image, mut runtime) = sixel_scene();
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (false, false));

    text_over(&doc, 3, 2, "Z");
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (false, false));

    doc.remove_node(image).unwrap();
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (false, false));

    text_over(&doc, 2, 2, "W");
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (true, true));
}

#[test]
fn inside_tmux_the_first_iterm2_frame_leaves_out_the_synchronized_update() {
    let (doc, _image, mut runtime) = sixel_scene();
    doc.set_image_protocol(ImageProtocol::ITerm2);
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (false, false));
}

#[test]
fn a_text_only_document_inside_tmux_keeps_the_synchronized_update() {
    let doc = Document::new();
    let text = doc.create_text("hi");
    doc.append_child(doc.root(), text).unwrap();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 3);
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    assert_eq!(synchronized(&runtime), (true, true));
}

/// The flushed text, and where the first image starts (`start`) and ends in it.
fn image_span(runtime: &HeadlessRuntime, start: &str) -> (String, usize, usize) {
    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    let begin = output.find(start).unwrap();
    let end = begin + output[begin..].find("\x1b\\").unwrap();
    (output, begin, end)
}

#[test]
fn inside_tmux_a_cell_written_in_a_sixel_image_redraws_it_before_nothing_else() {
    let (doc, _image, mut runtime) = sixel_scene();
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    text_over(&doc, 1, 0, "X");
    runtime.render_flushed().unwrap();

    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 0, 30, 36)]);
    let (output, begin, end) = image_span(&runtime, "\x1bP0;1;0q");
    assert!(output[..begin].contains('X'), "{output:?}");
    assert!(!output[end..].contains('X'), "{output:?}");
}

#[test]
fn inside_tmux_an_overlay_over_the_top_row_redraws_the_rows_left() {
    let (doc, _image, mut runtime) = sixel_scene();
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    text_over(&doc, 0, 0, "XXX");
    runtime.render_flushed().unwrap();

    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 1, 30, 18)]);
}

#[test]
fn inside_tmux_a_change_outside_a_sixel_image_does_not_redraw_it() {
    let (doc, _image, mut runtime) = sixel_scene();
    in_tmux(&mut runtime);
    runtime.render_flushed().unwrap();
    text_over(&doc, 3, 2, "Z");
    runtime.render_flushed().unwrap();

    assert_eq!(sixel_draws(runtime.flush_output()), []);
    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert!(output.contains('Z'), "{output:?}");
}

#[test]
fn inside_tmux_an_overlay_from_the_first_frame_is_written_before_a_sixel_image() {
    let (doc, _image, mut runtime) = sixel_scene();
    in_tmux(&mut runtime);
    text_over(&doc, 1, 0, "X");
    text_over(&doc, 2, 1, "Y");
    runtime.render_flushed().unwrap();

    let (output, begin, end) = image_span(&runtime, "\x1bP0;1;0q");
    assert!(output[..begin].contains('Y'), "{output:?}");
    assert!(!output[end..].contains('Y'), "{output:?}");
    assert!(!output[end..].contains('X'), "{output:?}");
}

#[test]
fn inside_tmux_an_iterm2_image_still_has_its_cover_written_after_it() {
    let (doc, _image, mut runtime) = sixel_scene();
    doc.set_image_protocol(ImageProtocol::ITerm2);
    in_tmux(&mut runtime);
    text_over(&doc, 2, 1, "Y");
    runtime.render_flushed().unwrap();

    let (output, _begin, end) = image_span(&runtime, "\x1bPtmux;");
    assert!(output[end..].contains('Y'), "{output:?}");
}

#[test]
fn switching_between_sixel_and_iterm2_redraws_with_the_new_protocol() {
    let (doc, image, mut runtime) = sixel_scene();
    runtime.render_flushed().unwrap();
    let sixel_id = shown_id(&doc, image);

    doc.set_image_protocol(ImageProtocol::ITerm2);
    runtime.render_flushed().unwrap();
    let output = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert_ne!(shown_id(&doc, image), sixel_id);
    assert_eq!(output.matches("\x1b]1337;File=").count(), 1, "{output:?}");
    assert_eq!(sixel_draws(runtime.flush_output()), []);

    doc.set_image_protocol(ImageProtocol::Sixel);
    runtime.render_flushed().unwrap();
    assert_eq!(sixel_draws(runtime.flush_output()), [(0, 0, 30, 36)]);
}

fn kitty_image(doc: &Document, columns: u16, rows: u16, data: Arc<ImageData>) -> NodeId {
    let image = image_at_start(doc, |style| {
        style.width(Length::Cells(columns));
        style.height(Length::Cells(rows));
    });
    doc.set_image_fit(image, ImageFit::Fill).unwrap();
    doc.set_image(image, data).unwrap();
    doc.set_image_protocol(ImageProtocol::Kitty);
    image
}

#[test]
fn an_image_is_uploaded_at_its_fitted_pixel_size_before_its_cells() {
    let doc = Document::new();
    let image = kitty_image(&doc, 2, 1, pixels(2, 2, &[RED, GREEN, BLUE, WHITE]));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 1);
    runtime.render_flushed().unwrap();

    let output = runtime.flush_output();
    let commands = graphics_commands(output);
    assert_eq!(commands.len(), 1);
    let keys = &commands[0].keys;
    let id = shown_id(&doc, image);
    for (key, value) in [
        ("a", "T"),
        ("U", "1"),
        ("f", "32"),
        ("o", "z"),
        ("s", "16"),
        ("v", "16"),
        ("c", "2"),
        ("r", "1"),
        ("q", "2"),
        ("m", "0"),
    ] {
        assert_eq!(keys[key], value, "{key}");
    }
    assert_eq!(keys["i"], id.to_string());

    let pixels = decode_upload(&commands);
    assert_eq!(pixels.len(), 16 * 16 * 4);
    let at = |x: usize, y: usize| &pixels[(y * 16 + x) * 4..][..4];
    assert_eq!(at(0, 0), RED);
    assert_eq!(at(15, 0), GREEN);
    assert_eq!(at(0, 15), BLUE);
    assert_eq!(at(15, 15), WHITE);

    let text = String::from_utf8_lossy(output);
    let begin_sync = text.find("\x1b[?2026h").unwrap();
    let command = text.find("\x1b_G").unwrap();
    let first_cell = text.find('\u{10EEEE}').unwrap();
    assert!(begin_sync < command && command < first_cell);
}

#[test]
fn a_large_upload_is_sent_in_chunks_kitty_accepts() {
    let mut state = 1u32;
    let noise: Vec<[u8; 4]> = (0..64 * 64)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [r, g, b, _] = state.to_be_bytes();
            [r, g, b, 255]
        })
        .collect();
    let doc = Document::new();
    kitty_image(&doc, 8, 4, pixels(64, 64, &noise));
    let mut runtime = HeadlessRuntime::new(doc, 8, 4);
    runtime.render_flushed().unwrap();

    let commands = graphics_commands(runtime.flush_output());
    assert!(commands.len() > 1);
    let (last, rest) = commands.split_last().unwrap();
    for command in rest {
        assert_eq!(command.keys["m"], "1");
        assert_eq!(command.payload.len(), 4096);
    }
    assert_eq!(last.keys["m"], "0");
    assert!(last.payload.len() <= 4096);
    for command in &commands[1..] {
        let mut keys: Vec<&str> = command.keys.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["m", "q"]);
    }
    assert_eq!(decode_upload(&commands).len(), 64 * 64 * 4);
}

#[test]
fn an_unchanged_image_is_not_uploaded_again() {
    let doc = Document::new();
    let image = kitty_image(&doc, 2, 1, solid_image(4, 4));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 1);
    runtime.render_flushed().unwrap();

    doc.update_style(image, |style| style.background(Color::black()))
        .unwrap();
    runtime.render_flushed().unwrap();
    assert!(graphics_commands(runtime.flush_output()).is_empty());
}

#[test]
fn a_resized_image_is_uploaded_under_a_new_id_and_the_old_one_deleted() {
    let doc = Document::new();
    let image = kitty_image(&doc, 2, 1, solid_image(4, 4));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render_flushed().unwrap();
    let first = shown_id(&doc, image);

    doc.update_style(image, |style| style.width(Length::Cells(3)))
        .unwrap();
    runtime.render_flushed().unwrap();
    let second = shown_id(&doc, image);
    assert_ne!(first, second);

    let commands = graphics_commands(runtime.flush_output());
    assert_eq!(deleted_ids(&commands), [first]);
    assert_eq!(uploaded_ids(&commands), [second]);
    assert_eq!(commands[1].keys["c"], "3");
}

#[test]
fn an_image_no_longer_drawn_as_placeholders_is_deleted() {
    let doc = Document::new();
    let image = kitty_image(&doc, 2, 1, solid_image(4, 4));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 3, 1);
    runtime.render_flushed().unwrap();
    let id = shown_id(&doc, image);

    doc.set_image_protocol(ImageProtocol::HalfBlock);
    runtime.render_flushed().unwrap();
    assert_eq!(
        deleted_ids(&graphics_commands(runtime.flush_output())),
        [id]
    );

    doc.set_image_protocol(ImageProtocol::Kitty);
    runtime.render_flushed().unwrap();
    assert_eq!(
        uploaded_ids(&graphics_commands(runtime.flush_output())),
        [id]
    );

    doc.remove_node(image).unwrap();
    runtime.render_flushed().unwrap();
    assert_eq!(
        deleted_ids(&graphics_commands(runtime.flush_output())),
        [id]
    );
}

#[test]
fn inside_tmux_image_commands_are_wrapped_for_passthrough() {
    let doc = Document::new();
    kitty_image(&doc, 2, 1, solid_image(4, 4));
    let mut runtime = HeadlessRuntime::new(doc, 3, 1);
    runtime.set_terminal_info(TerminalInfo {
        multiplexer: Some(Multiplexer {
            kind: MultiplexerKind::Tmux,
            version: None,
            passthrough: true,
        }),
        ..TerminalInfo::default()
    });
    runtime.render_flushed().unwrap();

    let text = String::from_utf8_lossy(runtime.flush_output()).into_owned();
    assert!(text.contains("\x1bPtmux;\x1b\x1b_Ga=T,"), "{text:?}");
    assert!(
        !text.replace("\x1b\x1b_G", "").contains("\x1b_G"),
        "every command is wrapped: {text:?}"
    );
}

/// A canvas filling the screen that redraws itself full of `#` at every size it reports.
fn self_sizing_canvas() -> Document {
    let doc = Document::new();
    let canvas = doc.create_canvas();
    let mut style = Style::new();
    style.flex_grow(1.0);
    doc.set_style(canvas, &style).unwrap();
    doc.append_child(doc.root(), canvas).unwrap();
    let d = doc.clone();
    doc.on_size_change(canvas, move |event| {
        let mut buffer = CanvasBuffer::new(event.width, event.height);
        for y in 0..event.height {
            buffer.text(
                0,
                y,
                &"#".repeat(usize::from(event.width)),
                CanvasStyle::default(),
            );
        }
        d.set_canvas(canvas, buffer).unwrap();
    })
    .unwrap();
    doc
}

#[test]
fn a_redraw_for_a_new_size_shows_in_the_same_frame() {
    let doc = self_sizing_canvas();
    let frames = Arc::new(AtomicUsize::new(0));
    let count = frames.clone();
    doc.on_post_frame(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let mut runtime = HeadlessRuntime::new(doc, 4, 2);

    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 1, 4), "####");

    runtime.resize(6, 3);
    runtime.render().unwrap();
    for y in 0..3 {
        assert_eq!(row_text(&runtime, y, 6), "######");
    }
    assert_eq!(frames.load(Ordering::Relaxed), 2);
}

#[test]
fn a_listener_that_keeps_resizing_its_node_is_cut_off_after_the_round_limit() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let d = doc.clone();
    doc.on_size_change(node, move |event| {
        count.fetch_add(1, Ordering::Relaxed);
        d.update_style(node, |style| style.width(Length::Cells(event.width + 1)))
            .unwrap();
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 20, 1);
    runtime.render().unwrap();
    // One call per round before painting, and the last change delivered after the frame.
    assert_eq!(
        calls.load(Ordering::Relaxed),
        crate::runtime_event::SIZE_CHANGE_ROUNDS + 1
    );
}

#[test]
fn a_canvas_takes_no_children() {
    let doc = Document::new();
    let canvas = doc.create_canvas();
    let child = doc.create_box();
    let error = TuidomError::NodeCannotHaveChildren { id: canvas };
    assert_eq!(doc.append_child(canvas, child).unwrap_err(), error);

    let sibling = doc.create_box();
    doc.append_child(doc.root(), sibling).unwrap();
    assert_eq!(
        doc.insert_before(canvas, child, sibling).unwrap_err(),
        error
    );
    assert!(doc.children(canvas).is_empty());
    assert_eq!(doc.parent(child), None);
}

fn assert_takes_no_children(doc: &Document, node: NodeId) {
    let child = doc.create_box();
    let error = TuidomError::NodeCannotHaveChildren { id: node };
    assert_eq!(doc.append_child(node, child), Err(error.clone()));

    let sibling = doc.create_box();
    doc.append_child(doc.root(), sibling).unwrap();
    assert_eq!(doc.insert_before(node, child, sibling), Err(error));
    assert!(doc.children(node).is_empty());
    assert_eq!(doc.parent(child), None);
}

#[test]
fn a_text_node_takes_no_children() {
    let doc = Document::new();
    let text = doc.create_text("text");
    assert_takes_no_children(&doc, text);
}

#[test]
fn an_input_takes_no_children() {
    let doc = Document::new();
    let input = doc.create_input("input");
    assert_takes_no_children(&doc, input);
}

#[test]
fn a_frames_node_takes_no_children() {
    let doc = Document::new();
    let frames = doc.create_frames(["a", "b"], Duration::from_millis(100));
    assert_takes_no_children(&doc, frames);
}

/// A canvas under the root, sized by its buffer on both axes, holding `buffer`.
fn painted_canvas(buffer: CanvasBuffer, style: impl FnOnce(&mut Style)) -> (Document, NodeId) {
    let doc = Document::new();
    let canvas = doc.create_canvas();
    let mut canvas_style = Style::new();
    canvas_style.align_self(AlignSelf::FlexStart);
    canvas_style.flex_shrink(0.0);
    style(&mut canvas_style);
    doc.set_style(canvas, &canvas_style).unwrap();
    doc.set_canvas(canvas, buffer).unwrap();
    doc.append_child(doc.root(), canvas).unwrap();
    (doc, canvas)
}

#[test]
fn a_canvas_draws_from_its_content_origin() {
    let (doc, _) = painted_canvas(canvas_buffer(2, 1, "ab"), |style| {
        style.border(Border::new(BorderCharset::single()));
        style.padding(EdgeInsets::new(0, 0, 0, 1));
    });
    let mut runtime = HeadlessRuntime::new(doc, 6, 3);
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 6), "┌───┐ ");
    assert_eq!(row_text(&runtime, 1, 6), "│ ab│ ");
}

#[test]
fn a_canvas_crops_its_buffer_to_the_content_box() {
    let (doc, canvas) = painted_canvas(canvas_buffer(6, 2, "abcdef"), |style| {
        style.width(Length::Cells(3));
        style.height(Length::Cells(1));
    });
    let mut runtime = HeadlessRuntime::new(doc.clone(), 6, 2);
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 6), "abc   ");

    // A wide glyph whose second half falls outside the box is dropped whole.
    doc.set_canvas(canvas, canvas_buffer(4, 1, "ab日")).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 6), "ab    ");
    assert!(!runtime.cell(3, 0).unwrap().is_wide_continuation);
}

#[test]
fn canvas_cells_take_the_node_color_and_background_where_unset() {
    let red = CanvasStyle::default().color(Color::red()).italic();
    let green_bg = CanvasStyle::default().background(Color::rgb(0, 255, 0));
    let mut buffer = CanvasBuffer::new(4, 1);
    buffer.set(0, 0, "a", red);
    buffer.set(1, 0, "b", CanvasStyle::default());
    buffer.set(2, 0, "c", green_bg);
    let (doc, _) = painted_canvas(buffer, |style| {
        style.color(Color::blue());
        style.background(Color::black());
        style.bold(true);
    });
    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();

    let black = Some(ScreenColor::from_rgb(0, 0, 0));
    let blue = Some(ScreenColor::from_rgb(0, 0, 255));
    let a = runtime.cell(0, 0).unwrap();
    assert_eq!(
        (a.fg, a.bg, a.bold, a.italic),
        (Some(ScreenColor::from_rgb(255, 0, 0)), black, true, true)
    );
    let b = runtime.cell(1, 0).unwrap();
    assert_eq!((b.fg, b.bg, b.italic), (blue, black, false));
    let c = runtime.cell(2, 0).unwrap();
    assert_eq!((c.fg, c.bg), (blue, Some(ScreenColor::from_rgb(0, 255, 0))));
    let empty = runtime.cell(3, 0).unwrap();
    assert_eq!((empty.text.as_str(), empty.bg), (" ", black));
}

#[test]
fn canvas_cells_follow_color_variables_without_being_set_again() {
    let mut buffer = CanvasBuffer::new(1, 1);
    buffer.set(
        0,
        0,
        "a",
        CanvasStyle::default().color(Color::var("--accent")),
    );
    let (doc, _) = painted_canvas(buffer, |_| {});
    doc.set_color_var("--accent", Color::red());
    let mut runtime = HeadlessRuntime::new(doc.clone(), 1, 1);
    let mut fg = || {
        runtime.render().unwrap();
        runtime.cell(0, 0).unwrap().fg
    };
    assert_eq!(fg(), Some(ScreenColor::from_rgb(255, 0, 0)));

    doc.set_color_var("--accent", Color::blue());
    assert_eq!(fg(), Some(ScreenColor::from_rgb(0, 0, 255)));

    doc.update_style(doc.root(), |style| {
        style.color_var("--accent", Color::rgb(0, 255, 0));
    })
    .unwrap();
    assert_eq!(fg(), Some(ScreenColor::from_rgb(0, 255, 0)));
}

#[test]
fn canvas_colors_are_evaluated_at_the_canvas_node() {
    let mut buffer = CanvasBuffer::new(2, 1);
    let unresolved = CanvasStyle::default()
        .color(Color::var("--missing"))
        .background(Color::var("--missing"));
    buffer.set(0, 0, "a", unresolved);
    let contrasted = CanvasStyle::default().color(Color::current_bg().contrast());
    buffer.set(1, 0, "b", contrasted);
    let (doc, _) = painted_canvas(buffer, |style| {
        style.color(Color::blue());
        style.background(Color::white());
    });
    let mut runtime = HeadlessRuntime::new(doc, 2, 1);
    runtime.render().unwrap();

    let a = runtime.cell(0, 0).unwrap();
    assert_eq!(
        (a.fg, a.bg),
        (
            Some(ScreenColor::from_rgb(0, 0, 255)),
            Some(ScreenColor::from_rgb(255, 255, 255))
        )
    );
    let b = runtime.cell(1, 0).unwrap();
    assert_eq!(b.fg, Some(ScreenColor::from_rgb(0, 0, 0)));
}

#[test]
fn canvas_cells_can_be_struck_through_and_dim() {
    let mut buffer = CanvasBuffer::new(2, 1);
    buffer.set(0, 0, "a", CanvasStyle::default().strikethrough().dim());
    buffer.set(1, 0, "b", CanvasStyle::default());
    let (doc, _) = painted_canvas(buffer, |_| {});
    let mut runtime = HeadlessRuntime::new(doc, 2, 1);
    runtime.render().unwrap();

    let a = runtime.cell(0, 0).unwrap();
    assert_eq!((a.strikethrough, a.dim), (true, true));
    let b = runtime.cell(1, 0).unwrap();
    assert_eq!((b.strikethrough, b.dim), (false, false));
}

#[test]
fn canvas_cells_blend_with_the_node_opacity() {
    let mut buffer = CanvasBuffer::new(1, 1);
    buffer.set(0, 0, " ", CanvasStyle::default().background(Color::red()));
    let (doc, _) = painted_canvas(buffer, |style| style.opacity(0.5));
    doc.update_style(doc.root(), |style| style.background(Color::black()))
        .unwrap();
    let mut runtime = HeadlessRuntime::new(doc, 2, 1);
    runtime.render().unwrap();

    let bg = runtime.cell(0, 0).unwrap().bg.unwrap();
    assert!(
        (127..=128).contains(&bg.r),
        "half red over black, got {bg:?}"
    );
    assert_eq!((bg.g, bg.b), (0, 0));
}

#[test]
fn a_scrolled_canvas_shows_only_what_the_viewport_does() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.height(Length::Cells(2));
    // Wide enough that the scrollbar in its last column stays clear of the canvas.
    style.width(Length::Cells(4));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let canvas = doc.create_canvas();
    let mut style = Style::new();
    style.flex_shrink(0.0);
    doc.set_style(canvas, &style).unwrap();
    let mut buffer = CanvasBuffer::new(2, 4);
    for row in 0..4 {
        buffer.text(0, row, &format!("r{row}"), CanvasStyle::default());
    }
    doc.set_canvas(canvas, buffer).unwrap();
    doc.append_child(container, canvas).unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 3);
    runtime.render().unwrap();
    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 3), "r1 ");
    assert_eq!(row_text(&runtime, 1, 3), "r2 ");
    assert_eq!(row_text(&runtime, 2, 3), "   ");
}

#[test]
fn a_sibling_with_a_higher_z_index_draws_over_a_canvas() {
    let doc = Document::new();
    let overlay = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 1, y: 0 });
    style.z_index(1);
    doc.set_style(overlay, &style).unwrap();
    let text = doc.create_text("XY");
    doc.append_child(overlay, text).unwrap();
    doc.append_child(doc.root(), overlay).unwrap();

    let canvas = doc.create_canvas();
    doc.set_canvas(canvas, canvas_buffer(4, 1, "abcd")).unwrap();
    doc.append_child(doc.root(), canvas).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 4), "aXYd");
}

#[test]
fn performance_snapshot_exposes_recorded_metrics_and_detail() {
    let doc = Document::new();
    assert_eq!(doc.performance_snapshot().detail, PerformanceDetail::Basic);
    assert!(doc.performance_snapshot().latest.is_none());

    doc.set_performance_detail(PerformanceDetail::Detailed);
    doc.record_frame_metrics(
        Duration::from_millis(4),
        Duration::from_millis(1),
        crate::performance::RenderMetrics {
            diff_dirty_cells: 2,
            cells_flushed: 3,
            ..Default::default()
        },
        None,
        None,
    );

    let snapshot = doc.performance_snapshot();
    let latest = snapshot.latest.unwrap();
    assert_eq!(snapshot.detail, PerformanceDetail::Detailed);
    assert_eq!(snapshot.frame_count, 1);
    assert_eq!(latest.frame_time, Duration::from_millis(4));
    assert_eq!(latest.layout_time, Duration::from_millis(1));
    assert_eq!(latest.render.diff_dirty_cells, 2);
    assert_eq!(latest.render.cells_flushed, 3);
}

#[test]
fn attribute_api_sets_gets_removes_and_exposes_snapshot() {
    let doc = Document::new();
    let node = doc.create_box();

    doc.set_attr(node, String::from("role"), String::from("button"))
        .unwrap();
    assert_eq!(doc.attr(node, "role").unwrap(), Some("button".to_owned()));
    assert_eq!(
        doc.node(node).unwrap().attrs.get("role"),
        Some(&"button".to_owned())
    );

    doc.set_attr(node, "role", "tab").unwrap();
    assert_eq!(doc.attr(node, "role").unwrap(), Some("tab".to_owned()));

    doc.remove_attr(node, "role").unwrap();
    assert_eq!(doc.attr(node, "role").unwrap(), None);
    assert!(!doc.node(node).unwrap().attrs.contains_key("role"));
}

#[test]
fn attribute_api_rejects_missing_nodes_and_empty_keys() {
    let doc = Document::new();
    let node = doc.create_box();
    let missing = NodeId::new(999);

    assert_eq!(
        doc.set_attr(missing, "role", "button").unwrap_err(),
        TuidomError::NodeNotFound { id: missing }
    );
    assert_eq!(
        doc.attr(missing, "role").unwrap_err(),
        TuidomError::NodeNotFound { id: missing }
    );
    assert_eq!(
        doc.remove_attr(missing, "role").unwrap_err(),
        TuidomError::NodeNotFound { id: missing }
    );

    assert_eq!(
        doc.set_attr(node, "", "button").unwrap_err(),
        TuidomError::InvalidAttributeKey
    );
    assert_eq!(
        doc.attr(node, "").unwrap_err(),
        TuidomError::InvalidAttributeKey
    );
    assert_eq!(
        doc.remove_attr(node, "").unwrap_err(),
        TuidomError::InvalidAttributeKey
    );
}

#[tokio::test]
async fn attribute_mutations_notify_render() {
    let doc = Document::new();
    let node = doc.create_box();

    let notified = doc.inner.notify.notified();
    doc.set_attr(node, "role", "button").unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.remove_attr(node, "role").unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();
}

#[test]
fn position_resolves_from_set_inherit_and_default() {
    let doc = Document::new();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    doc.append_child(parent, child).unwrap();

    assert_eq!(doc.resolved_style(child).unwrap().position, Position::Flow);

    doc.update_style(parent, |style| {
        style.position(Position::Absolute { x: 3, y: -1 })
    })
    .unwrap();
    assert_eq!(
        doc.resolved_style(parent).unwrap().position,
        Position::Absolute { x: 3, y: -1 }
    );
    assert_eq!(doc.resolved_style(child).unwrap().position, Position::Flow);

    doc.update_style(child, |style| style.inherit_position())
        .unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().position,
        Position::Absolute { x: 3, y: -1 }
    );

    doc.update_style(child, |style| style.unset_position())
        .unwrap();
    assert_eq!(doc.resolved_style(child).unwrap().position, Position::Flow);
}

#[test]
fn create_input_node_is_focusable_by_default() {
    let doc = Document::new();
    let input = doc.create_input("hello");

    assert!(doc.is_focusable(input).unwrap());
    assert!(matches!(
        doc.node(input).unwrap().kind,
        NodeKindView::Input {
            value,
            cursor: 5,
            selection: None,
            multiline: false,
            mask: None,
            cursor_at_row_end: false,
        } if value == "hello"
    ));
}

#[test]
fn padding_affects_rendered_child_position() {
    let doc = Document::new();
    let text = doc.create_text("A");
    doc.append_child(doc.root(), text).unwrap();

    let mut style = Style::new();
    style.padding(EdgeInsets::new(1, 0, 0, 2));
    style.align_items(AlignItems::FlexStart);
    doc.set_style(doc.root(), &style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 5, 3);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, " ");
    assert_eq!(runtime.cell(2, 1).unwrap().text, "A");
}

/// An absolute node overflowing its parent must paint and hit-test at its offset
/// position, which exercises layout, paint, and `node_at` against real layout rects.
#[test]
fn absolute_node_paints_and_hit_tests_outside_its_parent() {
    let doc = Document::new();

    let parent = doc.create_box();
    let mut parent_style = Style::new();
    parent_style.width(Length::Cells(2));
    parent_style.height(Length::Cells(1));
    doc.set_style(parent, &parent_style).unwrap();
    doc.append_child(doc.root(), parent).unwrap();

    // Anchored below-right of a 2x1 parent that sits at the origin.
    let badge = doc.create_text("X");
    let mut badge_style = Style::new();
    badge_style.position(Position::Absolute { x: 3, y: 2 });
    doc.set_style(badge, &badge_style).unwrap();
    doc.append_child(parent, badge).unwrap();

    let mut root_style = Style::new();
    root_style.align_items(AlignItems::FlexStart);
    doc.set_style(doc.root(), &root_style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 6, 4);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(3, 2).unwrap().text, "X");
    assert_eq!(doc.node_at(3, 2), Some(badge));
    assert_eq!(doc.node(badge).unwrap().layout.unwrap().rect.x, 3);
}

/// Absolute positioning must not let a descendant's `z_index` escape its parent
/// subtree: paint order stays subtree-atomic regardless of positioning mode.
#[test]
fn absolute_descendant_z_index_stays_inside_parent_subtree() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let absolute_child = doc.create_box();
    let sibling = doc.create_box();

    set_z_index(&doc, parent, 0);
    set_z_index(&doc, absolute_child, 999);
    set_z_index(&doc, sibling, 1);
    doc.update_style(absolute_child, |style| {
        style.position(Position::Absolute { x: 0, y: 0 })
    })
    .unwrap();

    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, absolute_child).unwrap();
    doc.append_child(root, sibling).unwrap();
    set_one_cell_layouts(&doc, &[root, parent, absolute_child, sibling]);

    assert_eq!(doc.node_at(0, 0), Some(sibling));
}

/// The pressed node is the focus target of the hit, so pressing a child marks the
/// focusable ancestor active rather than the child itself.
#[test]
fn mouse_down_activates_focus_target_and_mouse_up_clears_it() {
    let doc = Document::new();
    let button = doc.create_box();
    let label = doc.create_text("X");
    doc.append_child(doc.root(), button).unwrap();
    doc.append_child(button, label).unwrap();
    doc.set_focusable(button, true).unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    assert_eq!(doc.active(), None);

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    assert_eq!(doc.active(), Some(button));

    runtime.simulate_mouse_up(0, 0, MouseButton::Left);
    assert_eq!(doc.active(), None);
}

/// Releasing away from the pressed node must not leave it stuck active.
#[test]
fn mouse_up_outside_pressed_node_still_clears_active() {
    let doc = Document::new();
    let button = doc.create_box();
    let mut button_style = Style::new();
    button_style.width(Length::Cells(1));
    button_style.height(Length::Cells(1));
    doc.set_style(button, &button_style).unwrap();
    doc.append_child(doc.root(), button).unwrap();
    doc.set_focusable(button, true).unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 6, 3);
    runtime.render().unwrap();

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    assert_eq!(doc.active(), Some(button));

    runtime.simulate_mouse_up(5, 2, MouseButton::Left);
    assert_eq!(doc.active(), None);
}

#[test]
fn active_style_merges_over_focus_style_while_pressed() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.color(Color::white());
    base.background(Color::blue());
    doc.set_style(node, &base).unwrap();

    let mut focus_style = Style::new();
    focus_style.background(Color::yellow());
    doc.set_focus_style(node, &focus_style).unwrap();

    let mut active_style = Style::new();
    active_style.background(Color::red());
    doc.set_active_style(node, &active_style).unwrap();

    doc.focus(node).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::yellow())
    );

    // Active merges on top of focus, and only overrides what it sets.
    doc.set_active(node, true).unwrap();
    let pressed = doc.resolved_style(node).unwrap();
    assert_eq!(pressed.background, Some(ResolvedColor::red()));
    assert_eq!(pressed.color, ResolvedColor::white());

    doc.set_active(node, false).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::yellow())
    );
}

#[test]
fn releasing_a_node_that_is_not_pressed_does_nothing() {
    let doc = Document::new();
    let pressed = doc.create_box();
    let other = doc.create_box();
    doc.append_child(doc.root(), pressed).unwrap();
    doc.append_child(doc.root(), other).unwrap();

    doc.set_active(pressed, true).unwrap();
    assert_eq!(doc.set_active(other, false), Ok(()));
    assert_eq!(doc.active(), Some(pressed));

    doc.set_active(pressed, false).unwrap();
    assert_eq!(doc.active(), None);
}

#[test]
fn removing_the_active_node_clears_active_state() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    doc.set_active(node, true).unwrap();
    assert_eq!(doc.active(), Some(node));

    doc.remove_node(node).unwrap();
    assert_eq!(doc.active(), None);
}

#[test]
fn disabled_is_inherited_by_the_whole_subtree() {
    let doc = Document::new();
    let panel = doc.create_box();
    let child = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, child).unwrap();

    doc.set_disabled(panel, true).unwrap();

    assert!(doc.is_disabled(panel).unwrap());
    assert!(doc.is_effectively_disabled(child).unwrap());
    // The child is disabled through its ancestor, not in its own right.
    assert!(!doc.is_disabled(child).unwrap());

    doc.set_disabled(panel, false).unwrap();
    assert!(!doc.is_effectively_disabled(child).unwrap());
}

#[test]
fn disabled_nodes_cannot_be_focused_and_are_skipped_by_tab() {
    let doc = Document::new();
    let first = doc.create_box();
    let panel = doc.create_box();
    let inside_panel = doc.create_box();
    let last = doc.create_box();

    doc.append_child(doc.root(), first).unwrap();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, inside_panel).unwrap();
    doc.append_child(doc.root(), last).unwrap();
    for node in [first, inside_panel, last] {
        doc.set_focusable(node, true).unwrap();
    }

    doc.set_disabled(panel, true).unwrap();

    // Tab skips the whole disabled subtree rather than just the disabled node.
    doc.focus(first).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(last));

    assert!(doc.focus(inside_panel).is_err());
}

#[test]
fn disabling_a_node_blurs_it_and_clears_active() {
    let doc = Document::new();
    let panel = doc.create_box();
    let button = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, button).unwrap();
    doc.set_focusable(button, true).unwrap();

    doc.focus(button).unwrap();
    doc.set_active(button, true).unwrap();
    assert_eq!(doc.focused(), Some(button));
    assert_eq!(doc.active(), Some(button));

    // Disabling the ancestor must release focus and the pressed state held by the child.
    doc.set_disabled(panel, true).unwrap();
    assert_eq!(doc.focused(), None);
    assert_eq!(doc.active(), None);

    // An effectively disabled node cannot be made active again.
    doc.set_active(button, true).unwrap();
    assert_eq!(doc.active(), None);
}

#[test]
fn disabled_nodes_swallow_targeted_events() {
    let doc = Document::new();
    let panel = doc.create_box();
    let button = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, button).unwrap();

    // Empty boxes measure zero, so give them size for the hit test to land on the button.
    let mut sized = Style::new();
    sized.width(Length::Cells(2));
    sized.height(Length::Cells(1));
    doc.set_style(panel, &sized).unwrap();
    doc.set_style(button, &sized).unwrap();

    let panel_clicks = Arc::new(AtomicUsize::new(0));
    let button_clicks = Arc::new(AtomicUsize::new(0));
    {
        let panel_clicks = panel_clicks.clone();
        doc.on_click(panel, move |_| {
            panel_clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let button_clicks = button_clicks.clone();
        doc.on_click(button, move |_| {
            button_clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    runtime.simulate_click(0, 0);
    assert_eq!(button_clicks.load(Ordering::SeqCst), 1);
    assert_eq!(panel_clicks.load(Ordering::SeqCst), 1);

    // The disabled button drops the event rather than bubbling it to the enabled panel.
    doc.set_disabled(button, true).unwrap();
    runtime.simulate_click(0, 0);
    assert_eq!(button_clicks.load(Ordering::SeqCst), 1);
    assert_eq!(panel_clicks.load(Ordering::SeqCst), 1);
}

#[test]
fn disabled_style_merges_over_focus_and_active_styles() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.color(Color::white());
    base.background(Color::blue());
    doc.set_style(node, &base).unwrap();

    let mut focus_style = Style::new();
    focus_style.background(Color::yellow());
    doc.set_focus_style(node, &focus_style).unwrap();

    let mut disabled_style = Style::new();
    disabled_style.color(Color::black());
    doc.set_disabled_style(node, &disabled_style).unwrap();

    doc.focus(node).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::white()
    );

    // Disabling blurs the node, so the focus style drops and the disabled style applies.
    doc.set_disabled(node, true).unwrap();
    let disabled = doc.resolved_style(node).unwrap();
    assert_eq!(disabled.color, ResolvedColor::black());
    assert_eq!(disabled.background, Some(ResolvedColor::blue()));
}

#[test]
fn descendant_disabled_style_applies_through_a_disabled_ancestor() {
    let doc = Document::new();
    let panel = doc.create_box();
    let child = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, child).unwrap();

    let mut base = Style::new();
    base.color(Color::white());
    doc.set_style(child, &base).unwrap();

    let mut disabled_style = Style::new();
    disabled_style.color(Color::black());
    doc.set_disabled_style(child, &disabled_style).unwrap();

    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::white()
    );

    // The child defines its own disabled style, so disabling the panel restyles it.
    doc.set_disabled(panel, true).unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::black()
    );
}

#[test]
fn input_state_apis_read_write_and_normalize_offsets() {
    let doc = Document::new();
    let input = doc.create_input("a\u{301}b");

    assert_eq!(doc.input_value(input).unwrap(), "a\u{301}b");
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}b".len());

    doc.set_input_cursor(input, 1).unwrap();
    assert_eq!(doc.input_cursor(input).unwrap(), 0);

    let reversed_selection = std::ops::Range { start: 4, end: 1 };
    doc.set_input_selection(input, reversed_selection).unwrap();
    assert_eq!(doc.input_selection(input).unwrap(), Some(0..4));

    doc.clear_input_selection(input).unwrap();
    assert_eq!(doc.input_selection(input).unwrap(), None);

    doc.set_input_multiline(input, true).unwrap();
    assert!(doc.input_multiline(input).unwrap());

    doc.set_input_mask(input, Some('*')).unwrap();
    assert_eq!(doc.input_mask(input).unwrap(), Some('*'));

    doc.set_input_value(input, "xy").unwrap();
    assert_eq!(doc.input_value(input).unwrap(), "xy");
    assert_eq!(doc.input_cursor(input).unwrap(), 2);
}

#[test]
fn set_input_value_moves_the_cursor_to_the_end_and_drops_the_selection() {
    let doc = Document::new();
    let input = doc.create_input("hello");
    doc.set_input_cursor(input, 1).unwrap();
    doc.set_input_value(input, "hello world").unwrap();
    assert_eq!(doc.input_cursor(input).unwrap(), "hello world".len());

    doc.set_input_selection(input, 0..5).unwrap();
    doc.set_input_value(input, "hi").unwrap();
    assert_eq!(doc.input_cursor(input).unwrap(), 2);
    assert_eq!(doc.input_selection(input).unwrap(), None);
}

#[test]
fn input_state_apis_reject_non_input_nodes() {
    let doc = Document::new();
    let text = doc.create_text("hello");

    assert_eq!(
        doc.input_value(text).unwrap_err(),
        TuidomError::NodeNotInput { id: text }
    );
    assert_eq!(
        doc.set_input_value(text, "new").unwrap_err(),
        TuidomError::NodeNotInput { id: text }
    );
}

#[test]
fn cursor_style_fields_resolve_and_focus_style_overrides_them() {
    let doc = Document::new();
    let input = doc.create_input("hello");

    let mut base = Style::new();
    base.cursor_shape(CursorShape::Bar);
    doc.set_style(input, &base).unwrap();

    let resolved = doc.resolved_style(input).unwrap();
    assert_eq!(resolved.cursor_shape, CursorShape::Bar);

    let mut focus = Style::new();
    focus.cursor_shape(CursorShape::Underline);
    doc.set_focus_style(input, &focus).unwrap();
    doc.focus(input).unwrap();

    let focused = doc.resolved_style(input).unwrap();
    assert_eq!(focused.cursor_shape, CursorShape::Underline);
}

#[test]
fn border_resolves_and_defaults_to_none_with_a_foreground_following_color() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    let unset = doc.resolved_style(node).unwrap();
    assert_eq!(unset.border, Border::none());
    assert!(!unset.border.sides.any());
    // Unset border color means "follow the node's foreground", not "no color".
    assert_eq!(unset.border_color, None);

    let mut style = Style::new();
    style.border(Border::new(BorderCharset::double()));
    doc.set_style(node, &style).unwrap();

    let resolved = doc.resolved_style(node).unwrap();
    assert_eq!(resolved.border.charset, BorderCharset::double());
    assert_eq!(resolved.border.sides, Sides::ALL);
    assert_eq!(resolved.border_color, None);
}

#[test]
fn focus_style_recolors_a_border_without_respecifying_it() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.border(
        Border::new(BorderCharset::rounded()).with_sides(Sides::new(true, false, true, false)),
    );
    doc.set_style(node, &base).unwrap();

    // The whole point of border_color being its own property: a focus style changes the
    // color alone, and the charset and sides survive the merge untouched.
    let mut focus = Style::new();
    focus.border_color(Color::red());
    doc.set_focus_style(node, &focus).unwrap();
    doc.focus(node).unwrap();

    let focused = doc.resolved_style(node).unwrap();
    assert_eq!(focused.border_color, Some(ResolvedColor::red()));
    assert_eq!(focused.border.charset, BorderCharset::rounded());
    assert_eq!(focused.border.sides, Sides::new(true, false, true, false));
}

#[test]
fn border_none_in_a_pseudo_style_removes_a_base_border() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    let mut base = Style::new();
    base.border(Border::new(BorderCharset::single()));
    doc.set_style(node, &base).unwrap();

    let mut disabled = Style::new();
    disabled.border(Border::none());
    doc.set_disabled_style(node, &disabled).unwrap();
    doc.set_disabled(node, true).unwrap();

    let resolved = doc.resolved_style(node).unwrap();
    assert!(!resolved.border.sides.any());
}

#[test]
fn half_block_edges_resolve_with_both_colors_defaulting_to_follow_the_node() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    let unset = doc.resolved_style(node).unwrap();
    assert_eq!(unset.half_block_edges, Sides::NONE);

    let mut style = Style::new();
    style.half_block_edges(Sides::new(true, false, true, false));
    doc.set_style(node, &style).unwrap();

    let resolved = doc.resolved_style(node).unwrap();
    assert_eq!(
        resolved.half_block_edges,
        Sides::new(true, false, true, false)
    );
    // Unset inner means "follow the node's background"; unset outer means "keep what is
    // already painted there". Neither means "no color".
    assert_eq!(resolved.half_block_inner_color, None);
    assert_eq!(resolved.half_block_outer_color, None);
}

#[test]
fn focus_style_recolors_a_half_block_edge_without_respecifying_the_sides() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.half_block_edges(Sides::new(true, false, true, false));
    doc.set_style(node, &base).unwrap();

    let mut focus = Style::new();
    focus.half_block_inner_color(Color::red());
    doc.set_focus_style(node, &focus).unwrap();
    doc.focus(node).unwrap();

    let focused = doc.resolved_style(node).unwrap();
    assert_eq!(focused.half_block_inner_color, Some(ResolvedColor::red()));
    assert_eq!(
        focused.half_block_edges,
        Sides::new(true, false, true, false)
    );
}

fn bordered_box(doc: &Document, border: Border, width: u16, height: u16) -> NodeId {
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(width));
    style.height(Length::Cells(height));
    style.border(border);
    doc.set_style(node, &style).unwrap();
    node
}

fn row_text(runtime: &HeadlessRuntime, y: i32, width: i32) -> String {
    (0..width)
        .map(|x| runtime.cell(x, y).unwrap().text)
        .collect()
}

#[test]
fn border_presets_render_their_own_characters() {
    for (charset, expected) in [
        (BorderCharset::single(), ["┌──┐", "│  │", "└──┘"]),
        (BorderCharset::double(), ["╔══╗", "║  ║", "╚══╝"]),
        (BorderCharset::rounded(), ["╭──╮", "│  │", "╰──╯"]),
        (BorderCharset::thick(), ["┏━━┓", "┃  ┃", "┗━━┛"]),
        (BorderCharset::ascii(), ["+--+", "|  |", "+--+"]),
    ] {
        let doc = Document::new();
        bordered_box(&doc, Border::new(charset), 4, 3);

        let mut runtime = HeadlessRuntime::new(doc, 4, 3);
        runtime.render().unwrap();

        for (y, line) in expected.iter().enumerate() {
            assert_eq!(row_text(&runtime, y as i32, 4), *line);
        }
    }
}

#[test]
fn a_top_only_border_draws_a_clean_rule_without_stray_corners() {
    let doc = Document::new();
    bordered_box(
        &doc,
        Border::new(BorderCharset::single()).with_sides(Sides::new(true, false, false, false)),
        4,
        3,
    );

    let mut runtime = HeadlessRuntime::new(doc, 4, 3);
    runtime.render().unwrap();

    // The top side runs through both corner cells, because no vertical side meets it there.
    assert_eq!(row_text(&runtime, 0, 4), "────");
    assert_eq!(row_text(&runtime, 1, 4), "    ");
    assert_eq!(row_text(&runtime, 2, 4), "    ");
}

#[test]
fn adjacent_drawn_sides_still_meet_in_a_corner() {
    let doc = Document::new();
    bordered_box(
        &doc,
        Border::new(BorderCharset::single()).with_sides(Sides::new(true, false, false, true)),
        4,
        3,
    );

    let mut runtime = HeadlessRuntime::new(doc, 4, 3);
    runtime.render().unwrap();

    assert_eq!(row_text(&runtime, 0, 4), "┌───");
    assert_eq!(row_text(&runtime, 1, 4), "│   ");
    assert_eq!(row_text(&runtime, 2, 4), "│   ");
}

#[test]
fn border_color_follows_the_foreground_until_it_is_set() {
    let doc = Document::new();
    let node = bordered_box(&doc, Border::new(BorderCharset::single()), 4, 3);
    doc.update_style(node, |style| style.color(Color::red()))
        .unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 3);
    runtime.render().unwrap();
    let red = ScreenColor::from_rgb(255, 0, 0);
    assert_eq!(runtime.cell(0, 0).unwrap().fg, Some(red));

    runtime
        .document()
        .update_style(node, |style| style.border_color(Color::blue()))
        .unwrap();
    runtime.render().unwrap();

    // The border takes its own color; the node's foreground is unchanged.
    assert_eq!(
        runtime.cell(0, 0).unwrap().fg,
        Some(ScreenColor::from_rgb(0, 0, 255))
    );
    assert_eq!(
        runtime.document().resolved_style(node).unwrap().color,
        ResolvedColor::red()
    );
}

#[test]
fn a_bordered_node_clips_at_the_screen_edge() {
    let doc = Document::new();
    let node = bordered_box(&doc, Border::new(BorderCharset::single()), 4, 3);
    doc.update_style(node, |style| {
        style.position(Position::Absolute { x: -1, y: -1 })
    })
    .unwrap();

    // The top and left sides fall offscreen. What remains on the grid is the right side and
    // the bottom side, meeting in the bottom-right corner.
    let mut runtime = HeadlessRuntime::new(doc, 3, 2);
    runtime.render().unwrap();

    assert_eq!(row_text(&runtime, 0, 3), "  │");
    assert_eq!(row_text(&runtime, 1, 3), "──┘");
}

#[test]
fn a_translucent_overlay_blends_over_a_border() {
    let doc = Document::new();
    let node = bordered_box(&doc, Border::new(BorderCharset::single()), 4, 3);
    doc.update_style(node, |style| style.color(Color::white()))
        .unwrap();

    let overlay = doc.create_box();
    doc.append_child(doc.root(), overlay).unwrap();
    let mut overlay_style = Style::new();
    overlay_style.position(Position::Absolute { x: 0, y: 0 });
    overlay_style.width(Length::Percent(100.0));
    overlay_style.height(Length::Percent(100.0));
    overlay_style.background(Color::oklcha(0.0, 0.0, 0.0, 0.5));
    doc.set_style(overlay, &overlay_style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 3);
    runtime.render().unwrap();

    // A border glyph behaves exactly like a text glyph under a translucent fill: the glyph
    // survives, dimmed toward the overlay, and the overlay blends into the cell's background.
    let corner = runtime.cell(0, 0).unwrap();
    assert_eq!(corner.text, "┌");
    assert_eq!(corner.fg, Some(ScreenColor::from_rgb(127, 127, 127)));
    assert!(
        corner.bg.is_some(),
        "the translucent overlay should have blended into the border cell's background"
    );
}

#[test]
fn text_attributes_reach_the_cell() {
    let doc = Document::new();
    let text = doc.create_text("hi");
    doc.append_child(doc.root(), text).unwrap();
    doc.update_style(text, |style| {
        style.bold(true);
        style.underline(true);
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();

    let cell = runtime.cell(0, 0).unwrap();
    assert_eq!(cell.text, "h");
    assert!(cell.bold);
    assert!(cell.underline);
    assert!(!cell.italic);

    // An empty cell beside the text carries no attributes of its own.
    assert!(!runtime.cell(3, 0).unwrap().bold);
}

#[test]
fn a_focus_style_merges_text_attributes() {
    let doc = Document::new();
    let input = doc.create_input("hi");
    doc.append_child(doc.root(), input).unwrap();

    let mut focus = Style::new();
    focus.bold(true);
    doc.set_focus_style(input, &focus).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();
    assert!(!runtime.cell(0, 0).unwrap().bold);

    runtime.document().focus(input).unwrap();
    runtime.render().unwrap();
    assert!(runtime.cell(0, 0).unwrap().bold);
}

#[test]
fn attributes_survive_a_translucent_fill_and_are_cleared_by_an_opaque_one() {
    let doc = Document::new();
    let text = doc.create_text("hi");
    doc.append_child(doc.root(), text).unwrap();
    doc.update_style(text, |style| style.italic(true)).unwrap();

    let overlay = doc.create_box();
    doc.append_child(doc.root(), overlay).unwrap();
    let mut overlay_style = Style::new();
    overlay_style.position(Position::Absolute { x: 0, y: 0 });
    overlay_style.width(Length::Percent(100.0));
    overlay_style.height(Length::Percent(100.0));
    overlay_style.background(Color::oklcha(0.0, 0.0, 0.0, 0.5));
    doc.set_style(overlay, &overlay_style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();

    // The translucent fill keeps the glyph, so it keeps the glyph's attributes.
    let cell = runtime.cell(0, 0).unwrap();
    assert_eq!(cell.text, "h");
    assert!(cell.italic);

    // An opaque fill replaces the glyph, and the italics go with it.
    runtime
        .document()
        .update_style(overlay, |style| style.background(Color::blue()))
        .unwrap();
    runtime.render().unwrap();

    let cell = runtime.cell(0, 0).unwrap();
    assert_eq!(cell.text, " ");
    assert!(!cell.italic);
}

#[test]
fn input_layout_measures_displayed_single_line_multiline_and_masked_content() {
    let doc = Document::new();
    doc.update_style(doc.root(), |style| {
        style.align_items(AlignItems::FlexStart);
    })
    .unwrap();
    let input = doc.create_input("ab\ncdef");
    doc.append_child(doc.root(), input).unwrap();

    doc.compute_layout(20, 5).unwrap();
    let single_line = doc.node(input).unwrap().layout.unwrap().rect;
    assert_eq!(single_line.width, 7);
    assert_eq!(single_line.height, 1);

    doc.set_input_multiline(input, true).unwrap();
    doc.compute_layout(20, 5).unwrap();
    let multiline = doc.node(input).unwrap().layout.unwrap().rect;
    assert_eq!(multiline.width, 4);
    assert_eq!(multiline.height, 2);

    doc.set_input_value(input, "abcd").unwrap();
    doc.set_input_mask(input, Some('界')).unwrap();
    doc.compute_layout(20, 5).unwrap();
    let masked = doc.node(input).unwrap().layout.unwrap().rect;
    assert_eq!(masked.width, 8);
    assert_eq!(masked.height, 1);
}

#[test]
fn input_rendering_uses_display_content_without_changing_stored_value() {
    let doc = Document::new();
    doc.update_style(doc.root(), |style| {
        style.align_items(AlignItems::FlexStart);
    })
    .unwrap();
    let input = doc.create_input("ab\ncd");
    doc.append_child(doc.root(), input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 10, 4);
    runtime.render().unwrap();
    assert_eq!(runtime.cell(0, 0).unwrap().text, "a");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "b");
    assert_eq!(runtime.cell(2, 0).unwrap().text, " ");
    assert_eq!(runtime.cell(3, 0).unwrap().text, "c");

    runtime.document().set_input_multiline(input, true).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(0, 0).unwrap().text, "a");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "b");
    assert_eq!(runtime.cell(0, 1).unwrap().text, "c");

    runtime.document().set_input_mask(input, Some('*')).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(0, 0).unwrap().text, "*");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "*");
    assert_eq!(runtime.cell(0, 1).unwrap().text, "*");
    assert_eq!(runtime.document().input_value(input).unwrap(), "ab\ncd");
}

#[test]
fn single_line_input_scroll_keeps_cursor_visible() {
    let doc = Document::new();
    let input = doc.create_input("abcdef");
    doc.append_child(doc.root(), input).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(3));
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 8, 2);
    runtime.render().unwrap();
    runtime.document().set_input_cursor(input, 6).unwrap();
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, "e");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "f");
    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (2, 0));
    assert!(cursor.visible);

    runtime.document().set_input_cursor(input, 0).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(0, 0).unwrap().text, "a");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "b");
    assert_eq!(runtime.cell(2, 0).unwrap().text, "c");
}

#[test]
fn a_wide_glyph_cut_by_input_scroll_leaves_the_rest_in_place() {
    let doc = Document::new();
    let input = doc.create_input("a中b");
    doc.append_child(doc.root(), input).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(3));
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 8, 2);
    runtime.render().unwrap();
    runtime
        .document()
        .set_input_cursor(input, "a中b".len())
        .unwrap();
    runtime.render().unwrap();

    // Scrolled two cells, so 中 is cut in half: its visible half stays blank, and b keeps
    // its own column.
    assert_eq!(runtime.cell(0, 0).unwrap().text, " ");
    assert_eq!(runtime.cell(1, 0).unwrap().text, "b");
    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (2, 0));

    runtime.simulate_click(1, 0);
    assert_eq!(runtime.document().input_cursor(input).unwrap(), "a中".len());
}

#[test]
fn multiline_input_scroll_keeps_cursor_visible() {
    let doc = Document::new();
    let input = doc.create_input("a\nb\nc\nd");
    doc.append_child(doc.root(), input).unwrap();
    doc.set_input_multiline(input, true).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(2));
    style.height(Length::Cells(2));
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 8, 4);
    runtime.render().unwrap();
    runtime
        .document()
        .set_input_cursor(input, "a\nb\nc\nd".len())
        .unwrap();
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, "c");
    assert_eq!(runtime.cell(0, 1).unwrap().text, "d");
    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (1, 1));
    assert!(cursor.visible);
}

#[test]
fn padded_text_node_paints_inside_its_padding_box() {
    let doc = Document::new();
    let text = doc.create_text("hi");
    doc.append_child(doc.root(), text).unwrap();

    let mut style = Style::new();
    style.padding(EdgeInsets::all(1));
    style.background(Color::black());
    doc.set_style(text, &style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 6, 4);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(1, 1).unwrap().text, "h");
    assert_eq!(runtime.cell(2, 1).unwrap().text, "i");
    assert_eq!(runtime.cell(0, 0).unwrap().text, " ");

    // Padding is space inside the node, so the background still fills the whole rect.
    let background = Some(ScreenColor::from_rgb(0, 0, 0));
    assert_eq!(runtime.cell(0, 0).unwrap().bg, background);
    assert_eq!(runtime.cell(3, 3).unwrap().bg, background);
    assert_eq!(runtime.cell(4, 0).unwrap().bg, None);
}

#[test]
fn padded_input_places_cursor_and_scrolls_against_its_content_rect() {
    let doc = Document::new();
    let input = doc.create_input("abcdef");
    doc.append_child(doc.root(), input).unwrap();

    // Border-box width 5 minus one cell of padding per side leaves a 3-cell content rect,
    // whose origin is (1, 1).
    let mut style = Style::new();
    style.width(Length::Cells(5));
    style.height(Length::Cells(3));
    style.padding(EdgeInsets::all(1));
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 8, 4);
    runtime.render().unwrap();
    runtime.document().set_input_cursor(input, 6).unwrap();
    runtime.render().unwrap();

    assert_eq!(runtime.cell(1, 1).unwrap().text, "e");
    assert_eq!(runtime.cell(2, 1).unwrap().text, "f");
    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (3, 1));
    assert!(cursor.visible);

    runtime.document().set_input_cursor(input, 0).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(1, 1).unwrap().text, "a");
    assert_eq!(runtime.cell(3, 1).unwrap().text, "c");
    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (1, 1));
}

#[test]
fn focused_block_cursor_inverts_cell_and_exposes_metadata() {
    let doc = Document::new();
    let input = doc.create_input("A");
    let other = doc.create_input("B");
    doc.append_child(doc.root(), input).unwrap();
    doc.append_child(doc.root(), other).unwrap();

    let mut style = Style::new();
    style.width(Length::Cells(3));
    style.color(Color::black());
    doc.set_style(input, &style).unwrap();
    doc.set_style(other, &style).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 10, 2);
    runtime.render().unwrap();

    let cell = runtime.cell(1, 0).unwrap();
    assert_eq!(cell.text, " ");
    assert_eq!(cell.fg, None);
    assert_eq!(cell.bg, Some(ScreenColor::from_rgb(0, 0, 0)));

    let cursor = runtime.cursor().unwrap();
    assert_eq!((cursor.x, cursor.y), (1, 0));
    assert_eq!(cursor.shape, CursorShape::Block);
    assert_eq!(cursor.color, ScreenColor::from_rgb(0, 0, 0));
    assert!(cursor.visible);
}

#[test]
fn input_cursor_shapes_render_distinct_metadata_without_replacing_text() {
    let doc = Document::new();
    let input = doc.create_input("A");
    doc.append_child(doc.root(), input).unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    doc.focus(input).unwrap();

    let style = Style::new();
    doc.set_style(input, &style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 5, 2);

    for shape in [CursorShape::Block, CursorShape::Bar, CursorShape::Underline] {
        runtime
            .document()
            .update_style(input, |s| s.cursor_shape(shape))
            .unwrap();
        runtime.render().unwrap();

        assert_eq!(runtime.cell(0, 0).unwrap().text, "A");
        let cursor = runtime.cursor().unwrap();
        let cell = runtime.cell(0, 0).unwrap();
        if shape == CursorShape::Block {
            assert_eq!(cell.bg, Some(cursor.color));
        } else {
            assert_eq!(cell.bg, None);
        }
        assert_eq!(cursor.shape, shape);
        assert_eq!((cursor.x, cursor.y), (0, 0));
        assert!(cursor.visible);
    }
}

/// A focused input reading "AB" in black, its cursor of `shape` on the A at (0, 0), past the
/// blink its focus started.
fn cursor_on_a(shape: CursorShape) -> HeadlessRuntime {
    let doc = Document::new();
    let input = doc.create_input("AB");
    doc.append_child(doc.root(), input).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(3));
    style.color(Color::black());
    style.cursor_shape(shape);
    doc.set_style(input, &style).unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 5, 1);
    doc.focus(input).unwrap();
    runtime.advance_time(Duration::from_secs(5));
    runtime
}

/// Render, and whether the cell under the cursor came out inverted. Its character never
/// changes.
fn inverted(runtime: &mut HeadlessRuntime) -> bool {
    runtime.render().unwrap();
    let cell = runtime.cell(0, 0).unwrap();
    assert_eq!(cell.text, "A");
    cell.bg == Some(ScreenColor::from_rgb(0, 0, 0))
}

#[test]
fn a_blurred_window_hands_the_block_cursor_to_the_terminal() {
    let mut runtime = cursor_on_a(CursorShape::Block);
    assert!(inverted(&mut runtime));
    let cursor = runtime.cursor().unwrap();
    assert!(!cursor.native && !cursor.blinking);

    runtime.simulate_window_blur();
    assert!(!inverted(&mut runtime));
    let cursor = runtime.cursor().unwrap();
    assert_eq!(
        (cursor.x, cursor.y, cursor.shape),
        (0, 0, CursorShape::Block)
    );
    assert!(cursor.native && cursor.visible && !cursor.blinking);
}

#[test]
fn a_painted_block_blinks_after_the_window_regains_focus() {
    let mut runtime = cursor_on_a(CursorShape::Block);
    runtime.simulate_window_blur();
    runtime.simulate_window_focus();

    assert!(inverted(&mut runtime));
    assert!(runtime.cursor().unwrap().blinking);
    runtime.advance_time(Duration::from_millis(500));
    assert!(!inverted(&mut runtime), "an off phase");
    let cursor = runtime.cursor().unwrap();
    assert!(cursor.blinking && !cursor.visible && !cursor.native);
    runtime.advance_time(Duration::from_millis(500));
    assert!(inverted(&mut runtime));

    runtime.advance_time(Duration::from_millis(4000));
    assert!(inverted(&mut runtime), "steady once the blink is over");
    assert!(!runtime.cursor().unwrap().blinking);
}

#[test]
fn bar_and_underline_cursors_are_native_and_hidden_in_off_phases() {
    for shape in [CursorShape::Bar, CursorShape::Underline] {
        let mut runtime = cursor_on_a(shape);
        let cursor = |runtime: &mut HeadlessRuntime| {
            assert!(!inverted(runtime), "{shape:?} is never painted");
            let cursor = runtime.cursor().unwrap();
            assert!(cursor.native);
            assert_eq!(cursor.shape, shape);
            (cursor.visible, cursor.blinking)
        };
        assert_eq!(cursor(&mut runtime), (true, false));

        runtime.simulate_window_blur();
        assert_eq!(cursor(&mut runtime), (true, false));

        runtime.simulate_window_focus();
        assert_eq!(cursor(&mut runtime), (true, true));
        runtime.advance_time(Duration::from_millis(500));
        assert_eq!(cursor(&mut runtime), (false, true), "an off phase");
        runtime.advance_time(Duration::from_millis(4500));
        assert_eq!(cursor(&mut runtime), (true, false));
    }
}

const SHOW_CURSOR: &str = "\x1b[?25h";

/// Render through the flush, and what a terminal would have received.
fn flushed(runtime: &mut HeadlessRuntime) -> String {
    runtime.render_flushed().unwrap();
    String::from_utf8_lossy(runtime.flush_output()).into_owned()
}

#[test]
fn the_flush_shows_the_terminal_cursor_only_when_it_is_native() {
    let mut runtime = cursor_on_a(CursorShape::Block);
    assert!(!flushed(&mut runtime).contains(SHOW_CURSOR));

    runtime.simulate_window_blur();
    let out = flushed(&mut runtime);
    assert!(out.contains("\x1b[2 q"), "a steady block");
    assert!(out.contains(SHOW_CURSOR));

    runtime.simulate_window_focus();
    assert!(
        !flushed(&mut runtime).contains(SHOW_CURSOR),
        "a blinking block is painted"
    );
}

#[test]
fn the_flush_blinks_a_native_cursor_by_hiding_it() {
    for (shape, steady) in [
        (CursorShape::Bar, "\x1b[6 q"),
        (CursorShape::Underline, "\x1b[4 q"),
    ] {
        let mut runtime = cursor_on_a(shape);
        runtime.simulate_window_focus();
        let out = flushed(&mut runtime);
        assert!(
            out.contains(steady) && out.contains(SHOW_CURSOR),
            "{shape:?}"
        );

        runtime.advance_time(Duration::from_millis(500));
        assert!(!flushed(&mut runtime).contains(SHOW_CURSOR), "{shape:?}");

        runtime.advance_time(Duration::from_millis(500));
        let out = flushed(&mut runtime);
        assert!(
            out.contains(steady) && out.contains(SHOW_CURSOR),
            "{shape:?}"
        );
    }
}

#[test]
fn cursor_metadata_over_wide_grapheme_points_at_head_cell() {
    let doc = Document::new();
    let input = doc.create_input("界");
    doc.append_child(doc.root(), input).unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    doc.focus(input).unwrap();

    let mut style = Style::new();
    style.cursor_shape(CursorShape::Block);
    doc.set_style(input, &style).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 5, 2);
    runtime.render().unwrap();

    assert_eq!(runtime.cell(0, 0).unwrap().text, "界");
    assert_eq!(runtime.cell(0, 0).unwrap().width, 2);
    assert!(runtime.cell(1, 0).unwrap().is_wide_continuation);

    let cursor = runtime.cursor().unwrap();
    assert_eq!(runtime.cell(0, 0).unwrap().bg, Some(cursor.color));
    assert_eq!(runtime.cell(1, 0).unwrap().bg, None);
    assert_eq!((cursor.x, cursor.y), (0, 0));
    assert_eq!(cursor.shape, CursorShape::Block);
    assert!(cursor.visible);
}

#[test]
fn cursor_metadata_is_hidden_when_cursor_is_outside_screen() {
    let doc = Document::new();
    let spacer = doc.create_text("xxxxx");
    let input = doc.create_input("A");
    doc.append_child(doc.root(), spacer).unwrap();
    doc.append_child(doc.root(), input).unwrap();
    doc.focus(input).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 5, 2);
    runtime.render().unwrap();

    let cursor = runtime.cursor().unwrap();
    assert!(cursor.x >= i32::from(runtime.width()));
    assert_eq!(cursor.y, 0);
    assert!(!cursor.visible);
}

#[test]
fn input_default_action_inserts_text_and_replaces_selection() {
    let doc = Document::new();
    let input = doc.create_input("ac");
    doc.focus(input).unwrap();

    doc.set_input_cursor(input, 1).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('b')));
    assert_eq!(doc.input_value(input).unwrap(), "abc");
    assert_eq!(doc.input_cursor(input).unwrap(), 2);

    doc.set_input_selection(input, 1..3).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('z')));
    assert_eq!(doc.input_value(input).unwrap(), "az");
    assert_eq!(doc.input_cursor(input).unwrap(), 2);
    assert_eq!(doc.input_selection(input).unwrap(), None);
}

#[test]
fn input_default_action_deletes_by_grapheme() {
    let doc = Document::new();
    let input = doc.create_input("a\u{301}b");
    doc.focus(input).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Backspace));
    assert_eq!(doc.input_value(input).unwrap(), "a\u{301}");
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}".len());

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Backspace));
    assert_eq!(doc.input_value(input).unwrap(), "");
    assert_eq!(doc.input_cursor(input).unwrap(), 0);

    doc.set_input_value(input, "a\u{301}b").unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Delete));
    assert_eq!(doc.input_value(input).unwrap(), "b");
    assert_eq!(doc.input_cursor(input).unwrap(), 0);
}

#[test]
fn input_default_action_moves_cursor_by_grapheme_and_line() {
    let doc = Document::new();
    let input = doc.create_input("a\u{301}b\ncd");
    doc.focus(input).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Left));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}b\nc".len());
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Left));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}b\n".len());
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Home));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}b\n".len());
    doc.dispatch_key_press(KeyEvent::new(KeyCode::End));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}b\ncd".len());

    doc.set_input_cursor(input, "a\u{301}b".len()).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Left));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}".len());
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Left));
    assert_eq!(doc.input_cursor(input).unwrap(), 0);
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));
    assert_eq!(doc.input_cursor(input).unwrap(), "a\u{301}".len());
}

/// The goal column is the whole reason vertical motion carries state: without it the
/// short middle line would clamp the column and the second Down could not recover it,
/// so a run of Downs would walk leftward through the content.
#[test]
fn vertical_motion_holds_its_column_across_a_shorter_line() {
    let doc = Document::new();
    let input = doc.create_input("abcdef\nxy\nghijkl");
    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 6).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));
    assert_eq!(doc.input_cursor(input).unwrap(), "abcdef\nxy".len());

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));
    assert_eq!(doc.input_cursor(input).unwrap(), "abcdef\nxy\nghijkl".len());

    // Moving horizontally ends the run, so the next Up starts from where the cursor
    // actually is rather than from a column it no longer occupies.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Home));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Up));
    assert_eq!(doc.input_cursor(input).unwrap(), "abcdef\n".len());
}

/// Up on the first line is handled but unmoved: a key does not chain out to focus
/// navigation the way a wheel chains to an ancestor scroller.
#[test]
fn vertical_motion_in_a_multiline_input_does_not_escape_to_focus() {
    let doc = Document::new();
    let root = doc.root();
    let input = doc.create_input("ab\ncd");
    let sibling = doc.create_box();
    doc.set_input_multiline(input, true).unwrap();
    doc.append_child(root, input).unwrap();
    doc.append_child(root, sibling).unwrap();
    doc.set_focusable(sibling, true).unwrap();
    set_layout(
        &doc,
        root,
        LayoutRect {
            x: 0,
            y: 0,
            width: 4,
            height: 8,
        },
    );
    set_layout(
        &doc,
        input,
        LayoutRect {
            x: 0,
            y: 0,
            width: 4,
            height: 2,
        },
    );
    set_layout(
        &doc,
        sibling,
        LayoutRect {
            x: 0,
            y: 4,
            width: 4,
            height: 1,
        },
    );
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 1).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Up));

    assert_eq!(doc.focused(), Some(input));
    assert_eq!(doc.input_cursor(input).unwrap(), 1);
}

/// A single-line input has no line to move to, so Up and Down are not its keys — they
/// reach focus navigation instead of being swallowed for nothing.
#[test]
fn vertical_motion_in_a_single_line_input_moves_focus() {
    let doc = Document::new();
    let root = doc.root();
    let input = doc.create_input("abc");
    let below = doc.create_box();
    doc.append_child(root, input).unwrap();
    doc.append_child(root, below).unwrap();
    doc.set_focusable(below, true).unwrap();
    set_layout(
        &doc,
        root,
        LayoutRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        },
    );
    set_layout(
        &doc,
        input,
        LayoutRect {
            x: 0,
            y: 0,
            width: 4,
            height: 1,
        },
    );
    set_layout(
        &doc,
        below,
        LayoutRect {
            x: 0,
            y: 2,
            width: 4,
            height: 1,
        },
    );
    doc.focus(input).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));

    assert_eq!(doc.focused(), Some(below));
}

/// Page motion sizes itself on the input's laid-out height, keeping one row of overlap,
/// and stops at the end rather than paging whatever is behind it.
#[test]
fn page_motion_moves_by_the_visible_height_and_stops_at_the_end() {
    let doc = Document::new();
    let input = doc.create_input("l0\nl1\nl2\nl3\nl4\nl5");
    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    // Four visible rows means a page of three: one row is kept to read against.
    set_layout(
        &doc,
        input,
        LayoutRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        },
    );
    doc.set_input_cursor(input, 0).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));
    assert_eq!(doc.input_cursor(input).unwrap(), "l0\nl1\nl2\n".len());

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));
    assert_eq!(
        doc.input_cursor(input).unwrap(),
        "l0\nl1\nl2\nl3\nl4\n".len()
    );

    // Already on the last line: handled, unmoved.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));
    assert_eq!(
        doc.input_cursor(input).unwrap(),
        "l0\nl1\nl2\nl3\nl4\n".len()
    );

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageUp));
    assert_eq!(doc.input_cursor(input).unwrap(), "l0\nl1\n".len());
}

/// Control turns the line-wise pair into value-wise ends, and the arrows into word
/// motion. Plain Home and End keep their line scope in between.
#[test]
fn control_chords_move_by_word_and_to_the_value_ends() {
    let doc = Document::new();
    let input = doc.create_input("one two\nthree four");
    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 0).unwrap();

    let ctrl = KeyModifiers::CONTROL;
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::End, ctrl));
    assert_eq!(
        doc.input_cursor(input).unwrap(),
        "one two\nthree four".len()
    );

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Home, ctrl));
    assert_eq!(doc.input_cursor(input).unwrap(), 0);

    // Whitespace between words is skipped rather than counted as a word of its own.
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Right, ctrl));
    assert_eq!(doc.input_cursor(input).unwrap(), "one ".len());
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Right, ctrl));
    assert_eq!(doc.input_cursor(input).unwrap(), "one two\n".len());

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Left, ctrl));
    assert_eq!(doc.input_cursor(input).unwrap(), "one ".len());
}

/// Shifting back past the starting point has to keep growing from the same anchor rather
/// than starting over, which is why the anchor outlives the collapsed range in between.
#[test]
fn shift_extension_grows_from_a_fixed_anchor_in_both_directions() {
    let doc = Document::new();
    let input = doc.create_input("abcdef");
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 3).unwrap();
    let shift = KeyModifiers::SHIFT;

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Right, shift));
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Right, shift));
    assert_eq!(doc.input_selection(input).unwrap(), Some(3..5));
    assert_eq!(doc.input_cursor(input).unwrap(), 5);

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Left, shift));
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Left, shift));
    assert_eq!(doc.input_selection(input).unwrap(), None);
    assert_eq!(doc.input_cursor(input).unwrap(), 3);

    // Back through the anchor: the highlight returns on the other side of it.
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Left, shift));
    assert_eq!(doc.input_selection(input).unwrap(), Some(2..3));

    // An unshifted motion drops the anchor, so the next extension starts where the
    // cursor now is rather than reviving the old one.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));
    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Right, shift));
    assert_eq!(doc.input_selection(input).unwrap(), Some(3..4));
}

/// The case that rules out deriving the anchor from which end the cursor sits on: a drag
/// extends its high end past the glyph under it, so after a leftward drag the cursor
/// matches the range's start while the real anchor is neither end.
#[test]
fn shift_extension_after_a_drag_grows_from_the_drags_own_anchor() {
    let doc = Document::new();
    let input = doc.create_input("abcdef");
    doc.focus(input).unwrap();

    doc.drive_input_drag(input, 5, 2, false).unwrap();
    assert_eq!(doc.input_selection(input).unwrap(), Some(2..6));
    assert_eq!(doc.input_cursor(input).unwrap(), 2);

    // Anchored at 5, so moving the cursor to 3 leaves 3..5. Reading the anchor off the
    // range instead would give 6, and this would be 3..6.
    doc.dispatch_key_press(KeyEvent::with_modifiers(
        KeyCode::Right,
        KeyModifiers::SHIFT,
    ));
    assert_eq!(doc.input_selection(input).unwrap(), Some(3..5));
}

/// Vertical and line-wise motions extend on the same rule as the horizontal ones, since
/// shift is read once against the motion rather than per binding.
#[test]
fn shift_extension_covers_vertical_and_line_motions() {
    let doc = Document::new();
    let input = doc.create_input("abc\ndef");
    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 1).unwrap();
    let shift = KeyModifiers::SHIFT;

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Down, shift));
    assert_eq!(doc.input_selection(input).unwrap(), Some(1.."abc\nd".len()));

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Home, shift));
    assert_eq!(doc.input_selection(input).unwrap(), Some(1.."abc\n".len()));

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::End, shift));
    assert_eq!(
        doc.input_selection(input).unwrap(),
        Some(1.."abc\ndef".len())
    );
}

/// Ctrl+A arrives as a plain letter with control held, so it has to be caught above the
/// insert arm — the same collision that made the chord guard necessary in the first place.
#[test]
fn control_a_selects_all_and_the_next_keystroke_replaces_it() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "hello");

    doc.dispatch_key_press(KeyEvent::with_modifiers(
        KeyCode::Char('a'),
        KeyModifiers::CONTROL,
    ));
    assert_eq!(doc.input_selection(input).unwrap(), Some(0..5));
    assert_eq!(doc.input_value(input).unwrap(), "hello");
    assert!(seen.lock().unwrap().is_empty());

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));
    assert_eq!(doc.input_value(input).unwrap(), "x");
    assert_eq!(doc.input_cursor(input).unwrap(), 1);
    assert_eq!(doc.input_selection(input).unwrap(), None);
}

/// Ctrl+Up is not a binding, so it must not act like a plain Up — an unmatched chord
/// falls through instead of being quietly widened to its unmodified form.
#[test]
fn an_unbound_control_chord_does_not_act_as_its_plain_key() {
    let doc = Document::new();
    let input = doc.create_input("ab\ncd");
    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, "ab\nc".len()).unwrap();

    doc.dispatch_key_press(KeyEvent::with_modifiers(KeyCode::Up, KeyModifiers::CONTROL));

    assert_eq!(doc.input_cursor(input).unwrap(), "ab\nc".len());
}

#[test]
fn input_default_action_handles_enter_by_multiline_flag() {
    let doc = Document::new();
    let input = doc.create_input("ab");
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 1).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert_eq!(doc.input_value(input).unwrap(), "ab");

    doc.set_input_multiline(input, true).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert_eq!(doc.input_value(input).unwrap(), "a\nb");
}

#[test]
fn a_single_line_input_leaves_enter_to_the_other_defaults() {
    let doc = Document::new();
    let input = doc.create_input("ab");
    let next = doc.create_box();
    doc.set_focusable(next, true).unwrap();
    doc.append_child(doc.root(), input).unwrap();
    doc.append_child(doc.root(), next).unwrap();
    let mut keys = FocusKeys::default();
    keys.next.push((KeyCode::Enter, KeyModifiers::empty()));
    doc.set_focus_keys(keys);
    doc.focus(input).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert_eq!(doc.focused(), Some(next));

    doc.set_input_multiline(input, true).unwrap();
    doc.focus(input).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert_eq!(doc.focused(), Some(input));
    assert_eq!(doc.input_value(input).unwrap(), "ab\n");
}

fn edits_input_seen_at_root(doc: &Document, keys: &[(KeyCode, KeyModifiers)]) -> Vec<bool> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let handle = doc
        .on_key_press(doc.root(), move |key| {
            sink.lock().unwrap().push(key.edits_input());
        })
        .unwrap();
    for &(code, modifiers) in keys {
        doc.dispatch_key_press(KeyEvent::with_modifiers(code, modifiers));
    }
    doc.remove_listener(handle);
    seen.lock().unwrap().clone()
}

#[test]
fn edits_input_reports_only_keys_the_focused_input_takes() {
    let doc = Document::new();
    let input = doc.create_input("ab");
    doc.append_child(doc.root(), input).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 1).unwrap();
    let plain = KeyModifiers::empty();

    let seen = edits_input_seen_at_root(
        &doc,
        &[
            (KeyCode::Char('q'), plain),
            (KeyCode::Char('Q'), KeyModifiers::SHIFT),
            (KeyCode::Backspace, plain),
            (KeyCode::Left, plain),
            (KeyCode::Char('a'), KeyModifiers::CONTROL),
            (KeyCode::Char('s'), KeyModifiers::CONTROL),
            (KeyCode::Char('s'), KeyModifiers::ALT),
            (KeyCode::Esc, plain),
            (KeyCode::F(1), plain),
            (KeyCode::Enter, plain),
            (KeyCode::Up, plain),
        ],
    );

    assert_eq!(
        seen,
        [
            true, true, true, true, true, false, false, false, false, false, false
        ]
    );
}

#[test]
fn edits_input_is_false_only_for_a_motion_the_input_declines() {
    let doc = Document::new();
    let input = doc.create_input("ab\ncd");
    doc.append_child(doc.root(), input).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_multiline(input, true).unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    let plain = KeyModifiers::empty();

    // Out of room, a motion stays put and keeps the key.
    let multiline = edits_input_seen_at_root(&doc, &[(KeyCode::Left, plain), (KeyCode::Up, plain)]);
    doc.set_input_multiline(input, false).unwrap();
    let single_line = edits_input_seen_at_root(&doc, &[(KeyCode::Up, plain)]);

    assert_eq!(multiline, [true, true]);
    assert_eq!(single_line, [false]);
}

#[test]
fn edits_input_is_false_when_no_input_is_focused() {
    let doc = Document::new();
    let input = doc.create_input("");
    let other = doc.create_box();
    doc.set_focusable(other, true).unwrap();
    doc.append_child(doc.root(), input).unwrap();
    doc.append_child(doc.root(), other).unwrap();

    let unfocused = edits_input_seen_at_root(&doc, &[(KeyCode::Char('q'), KeyModifiers::empty())]);
    doc.focus(other).unwrap();
    let on_a_box = edits_input_seen_at_root(&doc, &[(KeyCode::Char('q'), KeyModifiers::empty())]);

    assert_eq!(unfocused, [false]);
    assert_eq!(on_a_box, [false]);
}

#[test]
fn prevent_default_skips_input_default_action() {
    let doc = Document::new();
    let input = doc.create_input("");
    doc.focus(input).unwrap();
    doc.on_key_press(input, |event| event.prevent_default())
        .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));

    assert_eq!(doc.input_value(input).unwrap(), "");
}

#[test]
fn input_default_action_takes_precedence_over_focus_navigation() {
    let doc = Document::new();
    let input = doc.create_input("a");
    let right = doc.create_box();
    doc.append_child(doc.root(), input).unwrap();
    doc.append_child(doc.root(), right).unwrap();
    doc.set_focusable(right, true).unwrap();
    set_layout(
        &doc,
        input,
        LayoutRect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
    );
    set_layout(
        &doc,
        right,
        LayoutRect {
            x: 2,
            y: 0,
            width: 1,
            height: 1,
        },
    );
    doc.focus(input).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));

    assert_eq!(doc.focused(), Some(input));
}

#[test]
fn node_ids_are_scoped_to_their_document() {
    let first = Document::new();
    let second = Document::new();
    let first_root = first.root();
    let second_root = second.root();

    assert_ne!(first_root, second_root);
    assert!(second.node(first_root).is_none());

    let mut style = Style::new();
    style.width(Length::Cells(1));
    assert_eq!(
        second.set_style(first_root, &style),
        Err(TuidomError::NodeNotFound { id: first_root })
    );
    assert!(second.node(second_root).is_some());
}

#[test]
fn creating_dom_nodes_creates_persistent_layout_nodes() {
    let doc = Document::new();
    let root = doc.create_box();
    let text = doc.create_text("hello");

    assert_eq!(doc.layout_node_count(), 3);
    assert_eq!(doc.layout_mapping_snapshot().len(), 3);
    assert!(
        doc.layout_mapping_snapshot()
            .iter()
            .any(|(id, _)| *id == root)
    );
    assert!(
        doc.layout_mapping_snapshot()
            .iter()
            .any(|(id, _)| *id == text)
    );
}

#[test]
fn repeated_layout_uses_same_taffy_nodes() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_text("hello");
    doc.append_child(root, child).unwrap();

    let before = doc.layout_mapping_snapshot();
    doc.compute_layout(20, 5).unwrap();
    doc.compute_layout(20, 5).unwrap();
    let after = doc.layout_mapping_snapshot();

    assert_eq!(before, after);
}

#[test]
fn a_node_without_a_layout_mapping_is_left_out_and_the_rest_is_laid_out() {
    let doc = Document::new();
    let unmapped = doc.create_box();
    let inside = doc.create_text("inside");
    let sibling = doc.create_text("sibling");
    doc.append_child(doc.root(), unmapped).unwrap();
    doc.append_child(unmapped, inside).unwrap();
    doc.append_child(doc.root(), sibling).unwrap();
    doc.compute_layout(20, 5).unwrap();

    doc.remove_layout_mapping_for_test(unmapped);
    doc.compute_layout(20, 5).unwrap();

    let laid_out = |node| doc.node(node).unwrap().layout.is_some();
    assert!(!laid_out(unmapped));
    assert!(!laid_out(inside));
    assert!(laid_out(doc.root()));
    assert!(laid_out(sibling));
}

#[test]
fn reparenting_syncs_taffy_child_order() {
    let doc = Document::new();
    let first_parent = doc.create_box();
    let second_parent = doc.create_box();
    let first = doc.create_text("first");
    let second = doc.create_text("second");
    let third = doc.create_text("third");

    doc.append_child(first_parent, first).unwrap();
    doc.append_child(first_parent, second).unwrap();
    doc.insert_before(first_parent, third, second).unwrap();
    assert_eq!(
        doc.layout_children(first_parent),
        vec![first, third, second]
    );

    doc.append_child(second_parent, third).unwrap();
    assert_eq!(doc.layout_children(first_parent), vec![first, second]);
    assert_eq!(doc.layout_children(second_parent), vec![third]);

    doc.insert_before(second_parent, first, third).unwrap();
    assert_eq!(doc.layout_children(first_parent), vec![second]);
    assert_eq!(doc.layout_children(second_parent), vec![first, third]);
}

#[test]
fn inherited_style_change_updates_layout_without_recreating_taffy_nodes() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();

    let mut root_style = Style::new();
    root_style.width(Length::Cells(10));
    root_style.height(Length::Cells(1));
    doc.set_style(root, &root_style).unwrap();

    let mut child_style = Style::new();
    child_style.inherit_width();
    child_style.height(Length::Cells(1));
    doc.set_style(child, &child_style).unwrap();

    doc.append_child(root, child).unwrap();
    let before = doc.layout_mapping_snapshot();

    doc.compute_layout(100, 10).unwrap();
    assert_eq!(doc.node(child).unwrap().layout.unwrap().rect.width, 10);

    doc.update_style(root, |style| style.width(Length::Cells(20)))
        .unwrap();
    doc.compute_layout(100, 10).unwrap();

    assert_eq!(doc.layout_mapping_snapshot(), before);
    assert_eq!(doc.node(child).unwrap().layout.unwrap().rect.width, 20);
}

#[test]
fn removing_subtree_removes_layout_nodes() {
    let doc = Document::new();
    let root = doc.create_box();
    let child = doc.create_box();
    let grandchild = doc.create_text("deep");

    doc.append_child(root, child).unwrap();
    doc.append_child(child, grandchild).unwrap();
    assert_eq!(doc.layout_node_count(), 4);

    doc.remove_node(child).unwrap();

    assert_eq!(doc.layout_node_count(), 2);
    assert_eq!(doc.layout_children(root), Vec::<NodeId>::new());
}

fn key_event() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('x'))
}

fn set_layout(doc: &Document, node: NodeId, layout: LayoutRect) {
    lock::rw_write(&doc.inner.layout_snapshot).insert(
        node,
        NodeLayout {
            rect: layout,
            ..NodeLayout::default()
        },
    );
}

fn one_cell() -> LayoutRect {
    LayoutRect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    }
}

fn set_one_cell_layouts(doc: &Document, nodes: &[NodeId]) {
    for node in nodes {
        set_layout(doc, *node, one_cell());
    }
}

fn set_z_index(doc: &Document, node: NodeId, z_index: i32) {
    doc.update_style(node, |style| style.z_index(z_index))
        .unwrap();
}

fn targeted_listener_count(doc: &Document) -> usize {
    lock::mutex(&doc.inner.targeted_listeners)
        .values()
        .map(Vec::len)
        .sum()
}

#[test]
fn node_at_returns_none_before_layout_is_available() {
    let doc = Document::new();
    assert_eq!(doc.node_at(0, 0), None);
}

#[test]
fn node_at_uses_layout_bounds() {
    let doc = Document::new();
    let root = doc.root();
    set_layout(&doc, root, one_cell());

    assert_eq!(doc.node_at(0, 0), Some(root));
    assert_eq!(doc.node_at(1, 0), None);
    assert_eq!(doc.node_at(0, 1), None);
    assert_eq!(doc.node_at(-1, 0), None);
}

#[test]
fn node_at_uses_dom_order_for_equal_z_index() {
    let doc = Document::new();
    let root = doc.root();
    let first = doc.create_box();
    let second = doc.create_box();

    doc.append_child(root, first).unwrap();
    doc.append_child(root, second).unwrap();
    set_one_cell_layouts(&doc, &[root, first, second]);

    assert_eq!(doc.node_at(0, 0), Some(second));
}

#[test]
fn node_at_uses_z_index_over_dom_order() {
    let doc = Document::new();
    let root = doc.root();
    let high = doc.create_box();
    let low = doc.create_box();

    set_z_index(&doc, high, 10);
    set_z_index(&doc, low, 0);
    doc.append_child(root, high).unwrap();
    doc.append_child(root, low).unwrap();
    set_one_cell_layouts(&doc, &[root, high, low]);

    assert_eq!(doc.node_at(0, 0), Some(high));
}

#[test]
fn node_at_skips_display_none_and_opacity_zero_nodes() {
    let doc = Document::new();
    let root = doc.root();
    let visible = doc.create_box();
    let hidden = doc.create_box();
    let transparent = doc.create_box();

    doc.update_style(hidden, |style| style.display(Display::None))
        .unwrap();
    doc.update_style(transparent, |style| style.opacity(0.0))
        .unwrap();
    doc.append_child(root, visible).unwrap();
    doc.append_child(root, hidden).unwrap();
    doc.append_child(root, transparent).unwrap();
    set_one_cell_layouts(&doc, &[root, visible, hidden, transparent]);

    assert_eq!(doc.node_at(0, 0), Some(visible));
}

#[test]
fn node_at_keeps_descendant_z_index_inside_parent_subtree() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let child = doc.create_box();
    let sibling = doc.create_box();

    set_z_index(&doc, parent, 0);
    set_z_index(&doc, child, 999);
    set_z_index(&doc, sibling, 1);
    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, child).unwrap();
    doc.append_child(root, sibling).unwrap();
    set_one_cell_layouts(&doc, &[root, parent, child, sibling]);

    assert_eq!(doc.node_at(0, 0), Some(sibling));
}

// ---------------------------------------------------------------------------
// Scrolling
// ---------------------------------------------------------------------------

/// A 10×4 screen with one `overflow_y: Scroll` column of eight one-row texts,
/// so the container's scrollable range is 4.
fn scrolling_column() -> (Document, NodeId, Vec<NodeId>) {
    let doc = Document::new();

    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let mut lines = Vec::new();
    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(container, text).unwrap();
        lines.push(text);
    }

    doc.compute_layout(10, 4).unwrap();
    (doc, container, lines)
}

#[test]
fn scroll_to_clamps_to_the_scrollable_range() {
    let (doc, container, _) = scrolling_column();

    doc.scroll_to(container, 5, 99).unwrap();
    // The horizontal axis is not scrollable, so it clamps to zero; the vertical
    // axis clamps to content minus viewport.
    let offset = doc.scroll_offset(container);
    assert_eq!((offset.x, offset.y), (0, 4));

    doc.scroll_by(container, 0, -1).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 3);

    doc.scroll_by(container, 0, -100).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 0);
}

/// An outer scroller, an inner one with nothing to scroll, and a focusable leaf inside
/// the inner one — the shape that makes keyboard chaining observable.
fn nested_scrolling_columns() -> (Document, NodeId, NodeId, NodeId) {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);

    let outer = doc.create_box();
    doc.set_style(outer, &column).unwrap();
    doc.append_child(doc.root(), outer).unwrap();

    // Scrollable in principle with nothing to scroll: what routing must skip past. The
    // explicit height matters — a Scroll axis drops the content-size floor, so left to
    // size itself this box would collapse to zero and *gain* a scroll range.
    let inner = doc.create_box();
    let mut inner_style = column.clone();
    inner_style.height(Length::Cells(1));
    inner_style.flex_shrink(0.0);
    doc.set_style(inner, &inner_style).unwrap();
    doc.append_child(outer, inner).unwrap();

    let leaf = doc.create_text("leaf");
    doc.append_child(inner, leaf).unwrap();
    doc.set_focusable(leaf, true).unwrap();

    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(outer, text).unwrap();
    }

    doc.compute_layout(10, 4).unwrap();
    (doc, outer, inner, leaf)
}

/// Page keys route the same way a wheel does: rootward to the nearest container that can
/// still move, skipping one that is scrollable but has nowhere to go.
#[test]
fn page_keys_scroll_the_nearest_container_that_can_move() {
    let (doc, outer, inner, leaf) = nested_scrolling_columns();
    doc.focus(leaf).unwrap();

    // Four visible rows means a page of three: one row is kept to read against.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));
    assert_eq!(doc.scroll_offset(outer).y, 3);
    assert_eq!(doc.scroll_offset(inner).y, 0);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageUp));
    assert_eq!(doc.scroll_offset(outer).y, 0);
}

/// Home and End take the whole range, clamped by `scroll_to` rather than by reading a
/// maximum here — so the extreme cannot disagree with the layout that defines it.
#[test]
fn home_and_end_reach_the_ends_of_the_scroll_range() {
    let (doc, container, lines) = scrolling_column();
    doc.set_focusable(lines[0], true).unwrap();
    doc.focus(lines[0]).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::End));
    assert_eq!(doc.scroll_offset(container).y, 4);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Home));
    assert_eq!(doc.scroll_offset(container).y, 0);
}

/// The precedence that keeps the two halves of this feature from colliding: an input
/// consumes its own page and line keys, so the container behind it never sees them.
#[test]
fn a_focused_input_takes_page_keys_before_the_container_behind_it() {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);

    let container = doc.create_box();
    doc.set_style(container, &column).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let input = doc.create_input("l0\nl1\nl2\nl3\nl4\nl5");
    doc.set_input_multiline(input, true).unwrap();
    doc.append_child(container, input).unwrap();
    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(container, text).unwrap();
    }

    doc.compute_layout(10, 4).unwrap();
    doc.focus(input).unwrap();
    doc.set_input_cursor(input, 0).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));

    assert!(doc.input_cursor(input).unwrap() > 0);
    assert_eq!(doc.scroll_offset(container).y, 0);
}

/// Keyboard scrolling is a default action like any other, so a listener can refuse it.
#[test]
fn prevent_default_on_a_key_press_suppresses_the_scroll() {
    let (doc, outer, _, leaf) = nested_scrolling_columns();
    doc.focus(leaf).unwrap();
    doc.on_key_press(leaf, |event| event.prevent_default())
        .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::PageDown));

    assert_eq!(doc.scroll_offset(outer).y, 0);
}

/// A pane with nothing focusable inside it never receives focus by hovering, so without
/// the pointer fallback its page keys would do nothing at all.
#[test]
fn page_keys_fall_back_to_the_pane_under_the_pointer() {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);

    let pane = doc.create_box();
    doc.set_style(pane, &column).unwrap();
    doc.append_child(doc.root(), pane).unwrap();
    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(pane, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    // An unmoved pointer is no pointer: the fallback must not invent a position.
    runtime.simulate_key(KeyCode::PageDown);
    assert_eq!(doc.scroll_offset(pane).y, 0);

    runtime.simulate_mouse_move(2, 2);
    assert_eq!(doc.focused(), None, "nothing in the pane is focusable");

    runtime.simulate_key(KeyCode::PageDown);
    assert_eq!(doc.scroll_offset(pane).y, 3);
}

/// The pointer is a fallback, not a priority. A parked mouse must not outrank a
/// deliberate Tab, since a keyboard user has no reason to think about where it sits.
#[test]
fn focus_outranks_the_pointer_when_the_two_disagree() {
    let doc = Document::new();
    let mut row = Style::new();
    row.flex_direction(FlexDirection::Row);
    doc.set_style(doc.root(), &row).unwrap();

    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);
    column.width(Length::Cells(5));

    let mut panes = Vec::new();
    for pane_index in 0..2 {
        let pane = doc.create_box();
        doc.set_style(pane, &column).unwrap();
        doc.append_child(doc.root(), pane).unwrap();
        for line in 0..8 {
            let text = doc.create_text(format!("p{pane_index}l{line}"));
            doc.append_child(pane, text).unwrap();
            // Only the left pane holds anything focusable.
            if pane_index == 0 && line == 0 {
                doc.set_focusable(text, true).unwrap();
                doc.focus(text).unwrap();
            }
        }
        panes.push(pane);
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    // Pointer parked over the right pane, focus deliberately in the left one.
    runtime.simulate_mouse_move(7, 2);
    runtime.simulate_key(KeyCode::PageDown);

    assert_eq!(doc.scroll_offset(panes[0]).y, 3);
    assert_eq!(doc.scroll_offset(panes[1]).y, 0);

    // Proves the assertion above was not vacuous: the same pointer position does reach
    // the right pane, and that pane can scroll — it was outranked, not unreachable.
    doc.blur();
    runtime.simulate_key(KeyCode::PageDown);
    assert_eq!(doc.scroll_offset(panes[1]).y, 3);
}

/// Arrows stay spatial focus navigation. A document where an arrow sometimes moves focus
/// and sometimes scrolls has no rule a user can learn, so the defaults bind none.
#[test]
fn arrow_keys_are_not_bound_to_scrolling_by_default() {
    let (doc, outer, _, leaf) = nested_scrolling_columns();
    doc.focus(leaf).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));

    assert_eq!(doc.scroll_offset(outer).y, 0);
    assert!(doc.scroll_keys().down.is_empty());
}

#[test]
fn only_scroll_overflow_is_scrollable() {
    let (doc, container, _) = scrolling_column();

    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Clip);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();

    doc.scroll_to(container, 0, 2).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn node_view_exposes_scrollport_and_max_scroll() {
    let (doc, container, lines) = scrolling_column();

    let layout = doc.node(container).unwrap().layout.unwrap();
    assert_eq!((layout.max_scroll_x, layout.max_scroll_y), (0, 4));
    // Borderless, so the scrollport is the whole rect.
    assert_eq!(layout.scrollport.height, layout.rect.height);
    assert_eq!(layout.scrollport.width, layout.rect.width);

    // A non-scroll node overflowed by nothing reports no scroll range either way.
    let line = doc.node(lines[0]).unwrap().layout.unwrap();
    assert_eq!((line.max_scroll_x, line.max_scroll_y), (0, 0));

    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.border(Border::new(BorderCharset::single()));
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();

    // The scrollport is the padding box: the border frames it on every side.
    let layout = doc.node(container).unwrap().layout.unwrap();
    assert_eq!(layout.scrollport.x, layout.rect.x + 1);
    assert_eq!(layout.scrollport.y, layout.rect.y + 1);
    assert_eq!(layout.scrollport.width, layout.rect.width - 2);
    assert_eq!(layout.scrollport.height, layout.rect.height - 2);
}

#[test]
fn node_view_max_scroll_is_zero_without_scroll_overflow() {
    let (doc, container, _) = scrolling_column();

    // Same overflowing content, but a Clip axis offers no scroll range.
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Clip);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();

    let layout = doc.node(container).unwrap().layout.unwrap();
    assert_eq!((layout.max_scroll_x, layout.max_scroll_y), (0, 0));
}

#[test]
fn scrolling_a_removed_node_errors() {
    let (doc, container, _) = scrolling_column();

    doc.remove_node(container).unwrap();
    assert!(doc.scroll_to(container, 0, 1).is_err());
}

#[test]
fn node_at_sees_scrolled_content_at_its_translated_position() {
    let (doc, container, lines) = scrolling_column();

    assert_eq!(doc.node_at(0, 0), Some(lines[0]));

    doc.scroll_to(container, 0, 2).unwrap();
    assert_eq!(doc.node_at(0, 0), Some(lines[2]));
    assert_eq!(doc.node_at(0, 3), Some(lines[5]));

    // The scrolled-away line is culled: no coordinate hits it.
    for y in 0..4 {
        assert_ne!(doc.node_at(0, y), Some(lines[0]));
    }
}

fn rect_of(doc: &Document, node: NodeId) -> LayoutRect {
    doc.node(node).unwrap().layout.unwrap().rect
}

#[test]
fn screen_rect_is_the_layout_rect_outside_any_scroller() {
    let (doc, container, lines) = scrolling_column();

    assert_eq!(doc.screen_rect(lines[3]), Some(rect_of(&doc, lines[3])));

    // A container's own offset moves its content, not the container.
    doc.scroll_to(container, 0, 2).unwrap();
    assert_eq!(doc.screen_rect(container), Some(rect_of(&doc, container)));
}

#[test]
fn screen_rect_follows_an_ancestors_scroll() {
    let (doc, container, lines) = scrolling_column();

    doc.scroll_to(container, 0, 2).unwrap();
    // Scrolling reran no layout: the rect stayed where layout put it.
    let rect = rect_of(&doc, lines[3]);
    assert_eq!(rect.y, 3);
    assert_eq!(doc.screen_rect(lines[3]), Some(LayoutRect { y: 1, ..rect }));
}

#[test]
fn a_clip_axis_does_not_shift_the_screen_rect() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 2).unwrap();

    // The stored offset survives the switch to Clip; paint ignores it, and so must this.
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Clip);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 2);

    assert_eq!(doc.screen_rect(lines[3]), Some(rect_of(&doc, lines[3])));
}

/// A 10×4 screen: an outer scrolling column holding a two-row inner scroller of six texts,
/// then eight texts of its own.
fn scroller_in_a_scroller() -> (Document, NodeId, NodeId, Vec<NodeId>) {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);

    let outer = doc.create_box();
    doc.set_style(outer, &column).unwrap();
    doc.append_child(doc.root(), outer).unwrap();

    let inner = doc.create_box();
    let mut inner_style = column.clone();
    inner_style.height(Length::Cells(2));
    inner_style.flex_shrink(0.0);
    doc.set_style(inner, &inner_style).unwrap();
    doc.append_child(outer, inner).unwrap();

    let mut inner_lines = Vec::new();
    for i in 0..6 {
        let text = doc.create_text(format!("in{i}"));
        doc.append_child(inner, text).unwrap();
        inner_lines.push(text);
    }
    for i in 0..8 {
        let text = doc.create_text(format!("out{i}"));
        doc.append_child(outer, text).unwrap();
    }

    doc.compute_layout(10, 4).unwrap();
    (doc, outer, inner, inner_lines)
}

#[test]
fn nested_scroll_offsets_add_up_and_match_the_painted_position() {
    let (doc, outer, inner, inner_lines) = scroller_in_a_scroller();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);

    doc.scroll_to(outer, 0, 1).unwrap();
    doc.scroll_to(inner, 0, 2).unwrap();
    runtime.render().unwrap();

    let rect = rect_of(&doc, inner_lines[3]);
    assert_eq!(rect.y, 3);
    let on_screen = doc.screen_rect(inner_lines[3]).unwrap();
    assert_eq!(on_screen, LayoutRect { y: 0, ..rect });

    let row: String = (0..3)
        .map(|x| runtime.cell(x, on_screen.y).unwrap().text)
        .collect();
    assert_eq!(row, "in3");
}

#[test]
fn screen_rect_is_none_without_a_layout() {
    let (doc, container, lines) = scrolling_column();

    let fresh = doc.create_text("new");
    doc.append_child(container, fresh).unwrap();
    assert_eq!(doc.screen_rect(fresh), None);

    doc.remove_node(lines[0]).unwrap();
    assert_eq!(doc.screen_rect(lines[0]), None);
}

#[test]
fn visible_rect_is_the_screen_rect_when_fully_shown() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 2).unwrap();

    assert_eq!(doc.visible_rect(lines[3]), doc.screen_rect(lines[3]));
    assert_eq!(doc.visible_rect(container), doc.screen_rect(container));
}

#[test]
fn visible_rect_is_none_for_a_node_scrolled_out() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 2).unwrap();

    // Above the viewport after the scroll, and below it from the start.
    assert_eq!(doc.visible_rect(lines[1]), None);
    assert_eq!(doc.visible_rect(lines[6]), None);
    assert!(doc.screen_rect(lines[6]).is_some());
}

#[test]
fn a_partly_scrolled_out_node_shows_its_visible_part() {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.overflow_y(Overflow::Scroll);
    let container = doc.create_box();
    doc.set_style(container, &column).unwrap();
    doc.append_child(doc.root(), container).unwrap();

    let filler = doc.create_text("top");
    doc.append_child(container, filler).unwrap();
    let tall = doc.create_box();
    let mut tall_style = Style::new();
    tall_style.width(Length::Cells(4));
    tall_style.height(Length::Cells(3));
    tall_style.flex_shrink(0.0);
    doc.set_style(tall, &tall_style).unwrap();
    doc.append_child(container, tall).unwrap();
    for i in 0..4 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(container, text).unwrap();
    }
    doc.compute_layout(10, 4).unwrap();

    // Rows 1–3 of a four-row viewport: all of it shows.
    assert_eq!(doc.visible_rect(tall), doc.screen_rect(tall));

    doc.scroll_to(container, 0, 2).unwrap();
    let on_screen = doc.screen_rect(tall).unwrap();
    assert_eq!(on_screen.y, -1);
    assert_eq!(
        doc.visible_rect(tall),
        Some(LayoutRect {
            y: 0,
            height: 2,
            ..on_screen
        })
    );
}

#[test]
fn a_clip_axis_bounds_to_the_padding_box_without_shifting() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 2).unwrap();

    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Clip);
    style.border(Border::new(BorderCharset::single()));
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();

    // The border takes rows 0 and 3, leaving rows 1 and 2 for the first two lines; the
    // stored offset does not shift them.
    assert_eq!(rect_of(&doc, lines[0]).y, 1);
    assert_eq!(doc.visible_rect(lines[0]), Some(rect_of(&doc, lines[0])));
    assert_eq!(doc.visible_rect(lines[1]), Some(rect_of(&doc, lines[1])));
    assert_eq!(rect_of(&doc, lines[2]).y, 3);
    assert_eq!(doc.visible_rect(lines[2]), None);
}

#[test]
fn the_terminal_bounds_the_visible_rect() {
    let doc = Document::new();
    let left = doc.create_text("hello");
    let mut style = Style::new();
    style.position(Position::Absolute { x: -3, y: 1 });
    doc.set_style(left, &style).unwrap();
    doc.append_child(doc.root(), left).unwrap();
    let below = doc.create_text("gone");
    style.position(Position::Absolute { x: 0, y: 4 });
    doc.set_style(below, &style).unwrap();
    doc.append_child(doc.root(), below).unwrap();
    doc.compute_layout(10, 4).unwrap();

    assert_eq!(
        doc.visible_rect(left),
        Some(LayoutRect {
            x: 0,
            y: 1,
            width: 2,
            height: 1
        })
    );
    assert_eq!(doc.visible_rect(below), None);
}

#[test]
fn a_hidden_or_empty_node_is_never_visible() {
    let (doc, container, lines) = scrolling_column();

    doc.update_style(lines[0], |style| style.opacity(0.0))
        .unwrap();
    assert_eq!(doc.visible_rect(lines[0]), None);
    assert!(doc.visible_rect(lines[1]).is_some());

    doc.update_style(container, |style| style.opacity(0.0))
        .unwrap();
    assert_eq!(doc.visible_rect(lines[1]), None);
    doc.update_style(container, |style| style.opacity(1.0))
        .unwrap();
    assert!(doc.visible_rect(lines[1]).is_some());

    // Until the next layout the snapshot still holds the hidden node's rect, so the style
    // alone has to rule it out.
    doc.update_style(container, |style| style.display(Display::None))
        .unwrap();
    assert_eq!(doc.visible_rect(lines[1]), None);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.visible_rect(lines[1]), None);

    let empty = doc.create_box();
    doc.append_child(doc.root(), empty).unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.screen_rect(empty).map(|rect| rect.width), Some(0));
    assert_eq!(doc.visible_rect(empty), None);
}

#[test]
fn visible_rect_is_none_without_a_layout() {
    let (doc, container, lines) = scrolling_column();

    let fresh = doc.create_text("new");
    doc.append_child(container, fresh).unwrap();
    assert_eq!(doc.visible_rect(fresh), None);

    doc.remove_node(lines[0]).unwrap();
    assert_eq!(doc.visible_rect(lines[0]), None);

    let never_laid_out = Document::new();
    assert_eq!(never_laid_out.visible_rect(never_laid_out.root()), None);
}

/// Every node's visible rect, read from the paint walk itself: the node's painted rect inside
/// its paint clip and the grid, or `None` for a node paint skipped.
fn painted_visible_rects(doc: &Document, width: u16, height: u16) -> HashMap<NodeId, LayoutRect> {
    let grid = ClipRect::UNBOUNDED
        .bound_x(0, i64::from(width))
        .bound_y(0, i64::from(height));
    paint_order(doc)
        .into_iter()
        .filter(|entry| entry.scrollbar.is_none())
        .filter_map(|entry| {
            let clip = ClipRect {
                left: entry.clip.left.max(grid.left),
                top: entry.clip.top.max(grid.top),
                right: entry.clip.right.min(grid.right),
                bottom: entry.clip.bottom.min(grid.bottom),
            };
            Some((entry.id, clip.visible_part(entry.layout)?))
        })
        .collect()
}

fn all_nodes(doc: &Document, node: NodeId, out: &mut Vec<NodeId>) {
    out.push(node);
    for child in doc.children(node) {
        all_nodes(doc, child, out);
    }
}

#[test]
fn visible_rect_agrees_with_paint_for_every_node() {
    let (doc, outer, inner, _) = scroller_in_a_scroller();

    // A bordered clip box inside the outer scroller, holding a node that spills past it, and
    // an absolute node hanging off the terminal's left edge.
    let clip_box = doc.create_box();
    let mut clip_style = Style::new();
    clip_style.width(Length::Cells(6));
    clip_style.height(Length::Cells(3));
    clip_style.flex_shrink(0.0);
    clip_style.overflow_x(Overflow::Clip);
    clip_style.overflow_y(Overflow::Clip);
    clip_style.border(Border::new(BorderCharset::single()));
    doc.set_style(clip_box, &clip_style).unwrap();
    doc.insert_before(outer, clip_box, doc.children(outer)[1])
        .unwrap();
    let spill = doc.create_text("spilling over");
    let mut spill_style = Style::new();
    spill_style.flex_shrink(0.0);
    doc.set_style(spill, &spill_style).unwrap();
    doc.append_child(clip_box, spill).unwrap();

    let hanging = doc.create_text("hanging");
    let mut hanging_style = Style::new();
    hanging_style.position(Position::Absolute { x: -4, y: 2 });
    doc.set_style(hanging, &hanging_style).unwrap();
    doc.append_child(doc.root(), hanging).unwrap();

    let mut nodes = Vec::new();
    all_nodes(&doc, doc.root(), &mut nodes);
    for (outer_y, inner_y) in [(0, 0), (1, 2), (2, 1), (3, 4)] {
        doc.compute_layout(10, 4).unwrap();
        doc.scroll_to(outer, 0, outer_y).unwrap();
        doc.scroll_to(inner, 0, inner_y).unwrap();

        let painted = painted_visible_rects(&doc, 10, 4);
        for &node in &nodes {
            assert_eq!(
                doc.visible_rect(node),
                painted.get(&node).copied(),
                "{node:?} at outer {outer_y}, inner {inner_y}"
            );
        }
        assert!(painted.len() > 4);
        assert!(painted.len() < nodes.len());
    }
}

#[test]
fn relayout_reclamps_scroll_offsets_when_content_shrinks() {
    let (doc, container, lines) = scrolling_column();

    doc.scroll_to(container, 0, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 4);

    for line in &lines[2..] {
        doc.remove_node(*line).unwrap();
    }
    doc.compute_layout(10, 4).unwrap();

    // Two rows of content in a four-row viewport leaves nothing to scroll.
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn relayout_reclamp_fires_on_scroll_with_the_clamped_offset() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 4).unwrap();

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = events.clone();
    doc.on_scroll(container, move |event| {
        events_for_handler
            .lock()
            .unwrap()
            .push((event.target(), event.x, event.y));
    })
    .unwrap();

    // Six rows of content in a four-row viewport: the offset clamps from 4 to 2.
    for line in &lines[6..] {
        doc.remove_node(*line).unwrap();
    }
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*events.lock().unwrap(), vec![(container, 0, 2)]);

    // A relayout that leaves the offset where it is reports nothing.
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn a_frames_reclamp_is_queued_rather_than_dispatched() {
    let (doc, container, lines) = scrolling_column();
    doc.scroll_to(container, 0, 4).unwrap();

    let calls = Arc::new(Mutex::new(0));
    let calls_for_handler = calls.clone();
    doc.on_scroll(container, move |_| *calls_for_handler.lock().unwrap() += 1)
        .unwrap();

    for line in &lines[6..] {
        doc.remove_node(*line).unwrap();
    }
    // A frame is laid out on the render task, which must not run the listener.
    let events = doc.compute_layout_for_frame(10, 4).unwrap();
    assert_eq!(*calls.lock().unwrap(), 0);
    assert!(matches!(
        events.as_slice(),
        [RuntimeEvent::ScrollClamped { node, offset }] if *node == container && offset.y == 2
    ));

    let mut state = RuntimeEventState::default();
    for event in events {
        process_runtime_event(&doc, event, &mut state);
    }
    assert_eq!(*calls.lock().unwrap(), 1);
}

/// A four-row scroll container that follows its end, holding `lines` one-row lines, laid out.
fn following_column(lines: usize) -> (Document, NodeId) {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.scroll_follow_end(true);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for _ in 0..lines {
        add_line(&doc, container);
    }
    doc.compute_layout(10, 4).unwrap();
    (doc, container)
}

fn add_line(doc: &Document, container: NodeId) {
    let text = doc.create_text("line");
    doc.append_child(container, text).unwrap();
}

#[test]
fn a_follower_stays_at_the_end_as_its_content_grows() {
    let (doc, container) = following_column(2);
    assert_eq!(doc.scroll_offset(container).y, 0);

    // Content that first overflows moves the offset off zero.
    for _ in 0..4 {
        add_line(&doc, container);
    }
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 2);

    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 3);
}

#[test]
fn a_follower_mounted_with_overflowing_content_starts_at_the_end() {
    let (doc, container) = following_column(8);
    assert_eq!(doc.scroll_offset(container).y, 4);
}

#[test]
fn a_follower_scrolled_up_stays_put_until_scrolled_back_to_the_end() {
    let (doc, container) = following_column(8);
    doc.scroll_to(container, 0, 1).unwrap();

    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 1);

    doc.scroll_to(container, 0, 5).unwrap();
    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 6);
}

#[test]
fn a_hidden_follower_scrolled_up_is_still_scrolled_up_when_shown() {
    let (doc, container) = following_column(8);
    doc.scroll_to(container, 0, 1).unwrap();

    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.scroll_follow_end(true);
    style.display(Display::None);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();

    add_line(&doc, container);
    style.display(Display::Flex);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 1);
}

#[test]
fn following_the_end_fires_on_scroll() {
    let (doc, container) = following_column(8);
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = events.clone();
    doc.on_scroll(container, move |event| {
        events_for_handler.lock().unwrap().push(event.y);
    })
    .unwrap();

    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*events.lock().unwrap(), vec![5]);
}

/// A ten-row scroll container that keeps its place, holding thirty one-row lines, laid out and
/// scrolled to row 10.
fn anchored_column(style: impl Fn(&mut Style)) -> (Document, NodeId, Vec<NodeId>) {
    let doc = Document::new();
    let container = doc.create_box();
    let mut container_style = Style::new();
    container_style.flex_direction(FlexDirection::Column);
    container_style.overflow_y(Overflow::Scroll);
    container_style.scroll_anchor(true);
    style(&mut container_style);
    doc.set_style(container, &container_style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    let rows = (0..30)
        .map(|_| {
            let row = doc.create_text("row");
            doc.append_child(container, row).unwrap();
            row
        })
        .collect();
    doc.compute_layout(10, 10).unwrap();
    doc.scroll_to(container, 0, 10).unwrap();
    (doc, container, rows)
}

fn insert_rows_before(doc: &Document, container: NodeId, before: NodeId, count: usize) {
    for _ in 0..count {
        let row = doc.create_text("new");
        doc.insert_before(container, row, before).unwrap();
    }
}

#[test]
fn an_anchored_container_keeps_its_top_row_when_rows_are_inserted_above() {
    let (doc, container, rows) = anchored_column(|_| {});
    assert_eq!(doc.screen_rect(rows[10]).unwrap().y, 0);

    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 15);
    assert_eq!(doc.screen_rect(rows[10]).unwrap().y, 0);
}

#[test]
fn an_anchored_container_keeps_its_view_when_a_row_above_grows() {
    let (doc, container, rows) = anchored_column(|_| {});
    doc.set_text_content(rows[3], "a\nb\nc\nd").unwrap();
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 13);
    assert_eq!(doc.screen_rect(rows[10]).unwrap().y, 0);
}

#[test]
fn an_anchored_container_counts_a_scroll_since_the_last_layout() {
    let (doc, container, rows) = anchored_column(|_| {});
    doc.scroll_to(container, 0, 12).unwrap();
    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 17);
    assert_eq!(doc.screen_rect(rows[12]).unwrap().y, 0);
}

#[test]
fn an_anchored_container_at_its_top_shows_rows_inserted_above() {
    let (doc, container, rows) = anchored_column(|_| {});
    doc.scroll_to(container, 0, 0).unwrap();
    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn an_anchored_container_whose_anchor_is_removed_keeps_the_next_row() {
    let (doc, container, rows) = anchored_column(|_| {});
    doc.remove_node(rows[10]).unwrap();
    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 14);
    assert_eq!(doc.screen_rect(rows[11]).unwrap().y, 1);
}

#[test]
fn following_the_end_wins_over_the_anchor_at_the_end() {
    let (doc, container, _) = anchored_column(|style| style.scroll_follow_end(true));
    doc.scroll_to(container, 0, 20).unwrap();
    for _ in 0..5 {
        add_line(&doc, container);
    }
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 25);
}

#[test]
fn a_follower_scrolled_up_is_anchored() {
    let (doc, container, rows) = anchored_column(|style| style.scroll_follow_end(true));
    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 15);
}

#[test]
fn a_pending_scroll_request_wins_over_the_anchor() {
    let (doc, container, rows) = anchored_column(|_| {});
    doc.scroll_to(container, 0, 22).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 20);
    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 22);
}

#[test]
fn an_anchored_container_shown_again_is_not_anchored() {
    let (doc, container, rows) = anchored_column(|_| {});
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.scroll_anchor(true);
    style.display(Display::None);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 10).unwrap();

    insert_rows_before(&doc, container, rows[0], 5);
    style.display(Display::Flex);
    doc.set_style(container, &style).unwrap();
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 10);
}

#[test]
fn anchoring_fires_on_scroll() {
    let (doc, container, rows) = anchored_column(|_| {});
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = events.clone();
    doc.on_scroll(container, move |event| {
        events_for_handler.lock().unwrap().push(event.y);
    })
    .unwrap();

    insert_rows_before(&doc, container, rows[0], 5);
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(*events.lock().unwrap(), vec![15]);
}

#[test]
fn a_container_that_does_not_follow_keeps_its_offset_as_content_grows() {
    let (doc, container, _) = scrolling_column();
    doc.scroll_to(container, 0, 4).unwrap();

    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 4);
}

/// A four-row scroll container holding eight one-row lines, laid out.
fn eight_lines() -> (Document, NodeId) {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for _ in 0..8 {
        add_line(&doc, container);
    }
    doc.compute_layout(10, 4).unwrap();
    (doc, container)
}

#[test]
fn a_scroll_past_the_end_lands_once_the_content_it_was_for_is_laid_out() {
    let (doc, container) = eight_lines();
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = events.clone();
    doc.on_scroll(container, move |event| {
        events_for_handler.lock().unwrap().push(event.y);
    })
    .unwrap();

    doc.scroll_to(container, 0, 6).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 4);
    add_line(&doc, container);
    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 6);
    assert_eq!(*events.lock().unwrap(), vec![4, 6]);
}

#[test]
fn a_request_past_the_end_goes_no_further_than_the_new_end() {
    let (doc, container) = eight_lines();
    doc.scroll_to(container, 0, 9).unwrap();
    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 5);
}

#[test]
fn another_scroll_cancels_a_request_past_the_end() {
    let (doc, container) = eight_lines();
    doc.scroll_to(container, 0, 6).unwrap();
    doc.scroll_by(container, 0, -2).unwrap();
    add_line(&doc, container);
    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 2);
}

#[test]
fn a_request_past_the_end_is_dropped_by_a_frame_with_no_relayout() {
    let (doc, container) = eight_lines();
    doc.scroll_to(container, 0, 6).unwrap();
    doc.compute_layout(10, 4).unwrap();
    add_line(&doc, container);
    add_line(&doc, container);
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 4);
}

type SizeLog = Arc<Mutex<Vec<(u16, u16)>>>;

/// A 6x3 box with a single border and one cell of padding on the left, under the root, plus
/// a log of the sizes its `on_size_change` listener saw.
fn sized_box() -> (Document, NodeId, SizeLog, ListenerHandle) {
    let doc = Document::new();
    let node = doc.create_box();
    let mut style = Style::new();
    style.width(Length::Cells(6));
    style.height(Length::Cells(3));
    style.border(Border::new(BorderCharset::single()));
    style.padding(EdgeInsets::new(0, 0, 0, 1));
    doc.set_style(node, &style).unwrap();
    doc.append_child(doc.root(), node).unwrap();

    let sizes = Arc::new(Mutex::new(Vec::new()));
    let log = sizes.clone();
    let handle = doc
        .on_size_change(node, move |event| {
            log.lock().unwrap().push((event.width, event.height));
        })
        .unwrap();
    (doc, node, sizes, handle)
}

#[test]
fn size_change_reports_the_content_box_on_first_layout() {
    let (doc, node, sizes, _) = sized_box();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*sizes.lock().unwrap(), [(3, 1)]);

    doc.compute_layout(10, 4).unwrap();
    assert_eq!(
        sizes.lock().unwrap().len(),
        1,
        "an unchanged frame reports nothing"
    );

    let second = Arc::new(Mutex::new(Vec::new()));
    let log = second.clone();
    doc.on_size_change(node, move |event| {
        log.lock().unwrap().push((event.width, event.height));
    })
    .unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*second.lock().unwrap(), [(3, 1)]);
    assert_eq!(*sizes.lock().unwrap(), [(3, 1), (3, 1)]);
}

#[test]
fn size_change_fires_once_per_new_size() {
    let (doc, node, sizes, _) = sized_box();
    doc.compute_layout(10, 4).unwrap();

    doc.update_style(node, |style| style.width(Length::Cells(8)))
        .unwrap();
    doc.compute_layout(10, 4).unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*sizes.lock().unwrap(), [(3, 1), (5, 1)]);
}

#[test]
fn moving_a_node_does_not_fire_size_change() {
    let (doc, node, sizes, _) = sized_box();
    doc.compute_layout(10, 4).unwrap();

    doc.update_style(node, |style| style.margin(EdgeInsets::new(0, 0, 0, 2)))
        .unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.x, 2);
    assert_eq!(*sizes.lock().unwrap(), [(3, 1)]);
}

#[test]
fn a_node_leaving_layout_reports_zero() {
    let (doc, node, sizes, _) = sized_box();
    doc.compute_layout(10, 4).unwrap();

    doc.update_style(node, |style| style.display(Display::None))
        .unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*sizes.lock().unwrap(), [(3, 1), (0, 0)]);
}

#[test]
fn removing_the_size_listener_or_the_node_stops_reports() {
    let (doc, node, sizes, handle) = sized_box();
    doc.compute_layout(10, 4).unwrap();
    assert!(doc.remove_listener(handle));
    assert!(doc.inner.reported_sizes.lock().unwrap().is_empty());

    doc.update_style(node, |style| style.width(Length::Cells(8)))
        .unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(*sizes.lock().unwrap(), [(3, 1)]);

    let (doc, node, _, _) = sized_box();
    doc.compute_layout(10, 4).unwrap();
    doc.remove_node(node).unwrap();
    assert!(doc.inner.reported_sizes.lock().unwrap().is_empty());
}

#[test]
fn a_size_listener_added_after_layout_is_reported_by_the_next_frame() {
    let doc = Document::new();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    let sizes = Arc::new(Mutex::new(Vec::new()));
    let log = sizes.clone();
    doc.on_size_change(doc.root(), move |event| {
        log.lock()
            .unwrap()
            .push((event.target(), event.width, event.height));
    })
    .unwrap();
    // Nothing about layout changed, so this frame skips its layout pass.
    let events = doc.compute_layout_for_frame(10, 4).unwrap();
    assert!(
        sizes.lock().unwrap().is_empty(),
        "a frame queues, never dispatches"
    );
    assert!(matches!(
        events.as_slice(),
        [RuntimeEvent::SizeChange { node, width: 10, height: 4 }] if *node == doc.root()
    ));

    // Already reported by the frame above, so the runtime's next frame has nothing to say.
    runtime.render().unwrap();
    assert!(sizes.lock().unwrap().is_empty());

    let mut state = RuntimeEventState::default();
    for event in events {
        process_runtime_event(&doc, event, &mut state);
    }
    assert_eq!(*sizes.lock().unwrap(), [(doc.root(), 10, 4)]);

    runtime.resize(12, 4);
    runtime.render().unwrap();
    assert_eq!(
        *sizes.lock().unwrap(),
        [(doc.root(), 10, 4), (doc.root(), 12, 4)]
    );
}

#[test]
fn wheel_scrolls_the_nearest_scrollable_ancestor() {
    let (doc, container, _) = scrolling_column();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    // Wheel down over a text deep inside the container.
    runtime.simulate_wheel(0, 0, -1);
    assert_eq!(doc.scroll_offset(container).y, 1);

    // Wheel up moves back toward the start.
    runtime.simulate_wheel(0, 0, 1);
    assert_eq!(doc.scroll_offset(container).y, 0);

    // At the start, a wheel up has nowhere to go and nothing else to scroll.
    runtime.simulate_wheel(0, 0, 1);
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn wheel_chains_to_the_outer_scroller_at_the_end() {
    let doc = Document::new();

    let outer = doc.create_box();
    let mut outer_style = Style::new();
    outer_style.flex_direction(FlexDirection::Column);
    outer_style.overflow_y(Overflow::Scroll);
    doc.set_style(outer, &outer_style).unwrap();
    doc.append_child(doc.root(), outer).unwrap();

    let inner = doc.create_box();
    let mut inner_style = Style::new();
    inner_style.flex_direction(FlexDirection::Column);
    inner_style.overflow_y(Overflow::Scroll);
    inner_style.height(Length::Cells(2));
    inner_style.flex_shrink(0.0);
    doc.set_style(inner, &inner_style).unwrap();
    doc.append_child(outer, inner).unwrap();
    for i in 0..3 {
        let text = doc.create_text(format!("b{i}"));
        doc.append_child(inner, text).unwrap();
    }

    for i in 0..4 {
        let text = doc.create_text(format!("a{i}"));
        doc.append_child(outer, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    // The inner scroller has one row to give; the wheel moves it first.
    runtime.simulate_wheel(0, 0, -1);
    assert_eq!(doc.scroll_offset(inner).y, 1);
    assert_eq!(doc.scroll_offset(outer).y, 0);

    // At its end, the next wheel chains to the outer scroller.
    runtime.simulate_wheel(0, 0, -1);
    assert_eq!(doc.scroll_offset(inner).y, 1);
    assert_eq!(doc.scroll_offset(outer).y, 1);
}

#[test]
fn horizontal_wheel_scrolls_the_horizontal_axis() {
    let doc = Document::new();

    let container = doc.create_box();
    let mut style = Style::new();
    style.width(Length::Cells(5));
    style.overflow_x(Overflow::Scroll);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for content in ["abcde", "fghij"] {
        let text = doc.create_text(content);
        doc.append_child(container, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 1);
    runtime.render().unwrap();

    runtime.simulate_horizontal_wheel(0, 0, -2);
    let offset = doc.scroll_offset(container);
    assert_eq!((offset.x, offset.y), (2, 0));
}

#[test]
fn on_scroll_fires_only_when_the_offset_changes() {
    let (doc, container, _) = scrolling_column();

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = events.clone();
    doc.on_scroll(container, move |event| {
        events_for_handler
            .lock()
            .unwrap()
            .push((event.target(), event.x, event.y));
    })
    .unwrap();

    doc.scroll_to(container, 0, 2).unwrap();
    doc.scroll_to(container, 0, 2).unwrap();
    doc.scroll_to(container, 0, 99).unwrap();
    doc.scroll_to(container, 0, 4).unwrap();

    assert_eq!(
        *events.lock().unwrap(),
        vec![(container, 0, 2), (container, 0, 4)]
    );
}

#[test]
fn prevent_default_suppresses_the_wheel_scroll() {
    let (doc, container, lines) = scrolling_column();

    doc.on_wheel(lines[0], |event| event.prevent_default())
        .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();
    runtime.simulate_wheel(0, 0, -1);

    assert_eq!(doc.scroll_offset(container).y, 0);
}

/// Downstream wiring of the spacer pattern: a scroll container holding a leading
/// spacer, the materialized window, and a trailing spacer, kept in sync with a
/// [`Virtualizer`]. This is the shape the `virtualize` module is designed around,
/// so it doubles as the end-to-end proof the engine primitives compose.
struct VirtualList {
    doc: Document,
    container: NodeId,
    lead: NodeId,
    trail: NodeId,
    virtualizer: Virtualizer,
    items: std::collections::BTreeMap<usize, NodeId>,
}

impl VirtualList {
    fn new(doc: &Document, count: usize) -> Self {
        let container = doc.create_box();
        let mut style = Style::new();
        style.flex_direction(FlexDirection::Column);
        style.overflow_y(Overflow::Scroll);
        style.scrollbar_show(ScrollbarShow::Never);
        doc.set_style(container, &style).unwrap();
        doc.append_child(doc.root(), container).unwrap();

        let lead = doc.create_box();
        doc.append_child(container, lead).unwrap();
        let trail = doc.create_box();
        doc.append_child(container, trail).unwrap();

        Self {
            doc: doc.clone(),
            container,
            lead,
            trail,
            virtualizer: Virtualizer::uniform(count, 1, 2),
            items: std::collections::BTreeMap::new(),
        }
    }

    fn apply(&mut self, offset: u16, viewport: u16) {
        let Some(update) = self.virtualizer.update(offset, viewport) else {
            return;
        };

        for range in update.remove {
            for index in range {
                if let Some(node) = self.items.remove(&index) {
                    self.doc.remove_node(node).unwrap();
                }
            }
        }
        for range in update.add {
            for index in range {
                let node = self.doc.create_text(format!("item{index}"));
                // Before the next materialized item, or before the trailing spacer.
                let before = self
                    .items
                    .range(index + 1..)
                    .next()
                    .map(|(_, node)| *node)
                    .unwrap_or(self.trail);
                self.doc
                    .insert_before(self.container, node, before)
                    .unwrap();
                self.items.insert(index, node);
            }
        }

        self.set_spacer(self.lead, update.window.lead);
        self.set_spacer(self.trail, update.window.trail);
    }

    fn set_spacer(&self, spacer: NodeId, cells: u64) {
        let mut style = Style::new();
        style.height(Length::Cells(u16::try_from(cells).unwrap_or(u16::MAX)));
        // An empty Box has no content floor, so default flex shrink would collapse
        // the spacer to fit the container — and with it the whole scroll range.
        style.flex_shrink(0.0);
        self.doc.set_style(spacer, &style).unwrap();
    }
}

#[test]
fn a_virtualized_list_stays_correct_and_bounded_over_large_scrolls() {
    let doc = Document::new();
    let list = Arc::new(Mutex::new(VirtualList::new(&doc, 10_000)));
    let container = list.lock().unwrap().container;

    let list_for_handler = list.clone();
    doc.on_scroll(container, move |event| {
        list_for_handler.lock().unwrap().apply(event.y, 4);
    })
    .unwrap();

    // Initial fill; every later window change flows from on_scroll.
    list.lock().unwrap().apply(0, 4);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    let row = |runtime: &HeadlessRuntime, y: i32| -> String {
        (0..10)
            .map(|x| runtime.cell(x, y).unwrap().text)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    assert_eq!(row(&runtime, 0), "item0");
    assert_eq!(row(&runtime, 3), "item3");

    // Spacers make the content its true total: 10k rows minus the 4-row viewport.
    let layout = doc.node(container).unwrap().layout.unwrap();
    assert_eq!(layout.max_scroll_y, 9_996);

    // A deep jump: the handler rebuilds the window before the next frame.
    doc.scroll_to(container, 0, 5_000).unwrap();
    runtime.render().unwrap();
    assert_eq!(row(&runtime, 0), "item5000");
    assert_eq!(row(&runtime, 3), "item5003");

    // The DOM holds the window plus overscan, never the collection: the four visible
    // items, two overscan on each side, both spacers, the container, and the root.
    assert_eq!(list.lock().unwrap().items.len(), 8);
    assert_eq!(doc.layout_node_count(), 12);

    // Clamped at the very end, the last items materialize flush with the bottom.
    doc.scroll_to(container, 0, u16::MAX).unwrap();
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(container).y, 9_996);
    assert_eq!(row(&runtime, 0), "item9996");
    assert_eq!(row(&runtime, 3), "item9999");
    assert!(doc.layout_node_count() <= 13);
}

#[test]
fn max_fps_defaults_to_uncapped_and_can_be_configured() {
    let doc = Document::new();

    assert!(lock::rw_read(&doc.inner.max_frame_interval).is_none());

    doc.set_max_fps(Some(120.0));
    assert_eq!(
        *lock::rw_read(&doc.inner.max_frame_interval),
        Some(Duration::try_from_secs_f64(1.0 / 120.0).unwrap())
    );

    doc.set_max_fps(None);
    assert!(lock::rw_read(&doc.inner.max_frame_interval).is_none());
}

#[test]
fn invalid_max_fps_values_disable_the_cap() {
    let doc = Document::new();

    for fps in [
        Some(0.0),
        Some(-1.0),
        Some(f64::NAN),
        Some(f64::MIN_POSITIVE),
    ] {
        doc.set_max_fps(fps);
        assert!(lock::rw_read(&doc.inner.max_frame_interval).is_none());
    }
}

#[test]
fn animation_fps_defaults_paced_and_none_unrestricts() {
    let doc = Document::new();

    assert!(lock::rw_read(&doc.inner.animation_frame_interval).is_some());

    doc.set_animation_fps(Some(30.0));
    assert_eq!(
        *lock::rw_read(&doc.inner.animation_frame_interval),
        Some(Duration::try_from_secs_f64(1.0 / 30.0).unwrap())
    );

    doc.set_animation_fps(None);
    assert!(lock::rw_read(&doc.inner.animation_frame_interval).is_none());

    doc.set_animation_fps(Some(f64::NAN));
    assert!(lock::rw_read(&doc.inner.animation_frame_interval).is_none());
}

#[test]
fn listener_handle_removes_registered_listener() {
    let doc = Document::new();
    let root = doc.root();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_handler = calls.clone();

    let handle = doc
        .on_key_press(root, move |_| {
            calls_for_handler.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();

    doc.dispatch_key_press(key_event());
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    assert!(doc.remove_listener(handle));
    assert!(!doc.remove_listener(handle));

    doc.dispatch_key_press(key_event());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn listener_handles_are_scoped_to_their_document() {
    let first = Document::new();
    let second = Document::new();
    let first_calls = Arc::new(AtomicUsize::new(0));
    let second_calls = Arc::new(AtomicUsize::new(0));

    let first_calls_for_handler = first_calls.clone();
    let first_handle = first
        .on_key_press(first.root(), move |_| {
            first_calls_for_handler.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();

    let second_calls_for_handler = second_calls.clone();
    second
        .on_key_press(second.root(), move |_| {
            second_calls_for_handler.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();

    assert!(!second.remove_listener(first_handle));

    first.dispatch_key_press(key_event());
    second.dispatch_key_press(key_event());
    assert_eq!(first_calls.load(Ordering::Relaxed), 1);
    assert_eq!(second_calls.load(Ordering::Relaxed), 1);
}

#[test]
fn listener_can_register_listener_during_dispatch() {
    let doc = Document::new();
    let root = doc.root();
    let calls = Arc::new(AtomicUsize::new(0));
    let doc_for_handler = doc.clone();
    let calls_for_handler = calls.clone();

    doc.on_key_press(root, move |_| {
        calls_for_handler.fetch_add(1, Ordering::Relaxed);
        let calls_for_new_handler = calls_for_handler.clone();
        doc_for_handler
            .on_key_press(root, move |_| {
                calls_for_new_handler.fetch_add(10, Ordering::Relaxed);
            })
            .unwrap();
    })
    .unwrap();

    doc.dispatch_key_press(key_event());
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    doc.dispatch_key_press(key_event());
    assert_eq!(calls.load(Ordering::Relaxed), 12);
}

#[test]
fn listener_panic_is_caught_and_later_listeners_still_run() {
    let doc = Document::new();
    let root = doc.root();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_handler = calls.clone();

    doc.on_key_press(root, |_| panic!("listener boom")).unwrap();
    doc.on_key_press(root, move |_| {
        calls_for_handler.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    doc.dispatch_key_press(key_event());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn key_dispatch_targets_root_until_focus_exists() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();
    doc.append_child(root, child).unwrap();

    let root_calls = Arc::new(AtomicUsize::new(0));
    let child_calls = Arc::new(AtomicUsize::new(0));

    let root_calls_for_handler = root_calls.clone();
    doc.on_key_press(root, move |_| {
        root_calls_for_handler.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    let child_calls_for_handler = child_calls.clone();
    doc.on_key_press(child, move |_| {
        child_calls_for_handler.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    doc.dispatch_key_press(key_event());

    assert_eq!(root_calls.load(Ordering::Relaxed), 1);
    assert_eq!(child_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn key_dispatch_targets_focused_node_when_present() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();
    doc.append_child(root, child).unwrap();
    doc.set_focusable(child, true).unwrap();
    doc.focus(child).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));

    let root_calls = calls.clone();
    doc.on_key_press(root, move |event| {
        root_calls.lock().unwrap().push((
            "root",
            event.target(),
            event.current_target(),
            event.phase(),
        ));
    })
    .unwrap();

    let child_calls = calls.clone();
    doc.on_key_press(child, move |event| {
        child_calls.lock().unwrap().push((
            "child",
            event.target(),
            event.current_target(),
            event.phase(),
        ));
    })
    .unwrap();

    doc.dispatch_key_press(key_event());

    assert_eq!(
        *calls.lock().unwrap(),
        vec![
            ("child", child, child, EventPhase::Target),
            ("root", child, root, EventPhase::Bubble),
        ]
    );
}

#[test]
fn focusable_state_and_manual_focus_api_work() {
    let doc = Document::new();
    let node = doc.create_box();

    assert_eq!(doc.focused(), None);
    assert!(!doc.is_focusable(node).unwrap());
    assert_eq!(
        doc.focus(node),
        Err(TuidomError::NodeNotFocusable { id: node })
    );

    doc.set_focusable(node, true).unwrap();
    assert!(doc.is_focusable(node).unwrap());
    doc.focus(node).unwrap();
    assert_eq!(doc.focused(), Some(node));

    doc.blur();
    assert_eq!(doc.focused(), None);
}

#[test]
fn focus_keys_default_to_standard_navigation_keys() {
    let doc = Document::new();

    assert_eq!(
        doc.focus_keys(),
        FocusKeys {
            next: vec![(KeyCode::Tab, KeyModifiers::empty())],
            previous: vec![(KeyCode::BackTab, KeyModifiers::empty())],
            up: vec![(KeyCode::Up, KeyModifiers::empty())],
            down: vec![(KeyCode::Down, KeyModifiers::empty())],
            left: vec![(KeyCode::Left, KeyModifiers::empty())],
            right: vec![(KeyCode::Right, KeyModifiers::empty())],
            blur: vec![(KeyCode::Esc, KeyModifiers::empty())],
        }
    );
}

#[test]
fn focus_keys_are_configurable() {
    let doc = Document::new();
    let plain = KeyModifiers::empty();
    let keys = FocusKeys {
        next: vec![(KeyCode::Char('n'), plain)],
        previous: vec![(KeyCode::Char('p'), plain)],
        up: vec![(KeyCode::Char('k'), plain)],
        down: vec![(KeyCode::Char('j'), plain)],
        left: vec![(KeyCode::Char('h'), plain)],
        right: vec![(KeyCode::Char('l'), plain)],
        blur: vec![(KeyCode::Char('q'), plain)],
    };

    doc.set_focus_keys(keys.clone());

    assert_eq!(doc.focus_keys(), keys);
}

#[test]
fn escape_dispatches_normally_when_no_node_is_focused() {
    let doc = Document::new();
    let root = doc.root();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_handler = calls.clone();
    doc.on_key_press(root, move |event| {
        if event.code == KeyCode::Esc {
            calls_for_handler.fetch_add(1, Ordering::Relaxed);
        }
    })
    .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Esc));

    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(doc.focused(), None);
}

#[test]
fn focus_style_merges_into_focused_node_style() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.width(Length::Cells(1));
    base.height(Length::Cells(1));
    base.color(Color::blue());
    doc.set_style(node, &base).unwrap();

    let mut focus = Style::new();
    focus.color(Color::red());
    focus.background(Color::green());
    doc.set_focus_style(node, &focus).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::blue()
    );
    assert_eq!(doc.resolved_style(node).unwrap().background, None);

    doc.focus(node).unwrap();
    let focused = doc.resolved_style(node).unwrap();
    assert_eq!(focused.width, Length::Cells(1));
    assert_eq!(focused.height, Length::Cells(1));
    assert_eq!(focused.color, ResolvedColor::red());
    assert_eq!(focused.background, Some(ResolvedColor::green()));

    doc.clear_focus_style(node).unwrap();
    let cleared = doc.resolved_style(node).unwrap();
    assert_eq!(cleared.color, ResolvedColor::blue());
    assert_eq!(cleared.background, None);
}

#[test]
fn focus_style_affects_rendered_output() {
    let doc = Document::new();
    let node = doc.create_text("A");
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut focus = Style::new();
    focus.color(Color::red());
    doc.set_focus_style(node, &focus).unwrap();
    doc.focus(node).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 5, 2);
    runtime.render().unwrap();

    let fg = runtime.cell(0, 0).unwrap().fg.unwrap();
    assert!(fg.r > fg.g);
    assert!(fg.r > fg.b);
}

#[test]
fn focus_style_layout_effect_refreshes_on_focus_change() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut base = Style::new();
    base.width(Length::Cells(1));
    base.height(Length::Cells(1));
    doc.set_style(node, &base).unwrap();

    let mut focus = Style::new();
    focus.width(Length::Cells(4));
    doc.set_focus_style(node, &focus).unwrap();

    doc.compute_layout(10, 3).unwrap();
    assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.width, 1);

    doc.focus(node).unwrap();
    doc.compute_layout(10, 3).unwrap();
    assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.width, 4);

    doc.blur();
    doc.compute_layout(10, 3).unwrap();
    assert_eq!(doc.node(node).unwrap().layout.unwrap().rect.width, 1);
}

#[test]
fn focus_default_action_blurs_on_configured_key() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();
    doc.focus(node).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Esc));

    assert_eq!(doc.focused(), None);
}

#[test]
fn prevent_default_skips_focus_default_action() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();
    doc.focus(node).unwrap();

    doc.on_key_press(node, |event| {
        if event.code == KeyCode::Esc {
            event.prevent_default();
        }
    })
    .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Esc));

    assert_eq!(doc.focused(), Some(node));
}

#[test]
fn configured_focus_keys_drive_default_actions() {
    let doc = Document::new();
    let first = doc.create_box();
    let second = doc.create_box();
    doc.append_child(doc.root(), first).unwrap();
    doc.append_child(doc.root(), second).unwrap();
    doc.set_focusable(first, true).unwrap();
    doc.set_focusable(second, true).unwrap();

    let keys = FocusKeys {
        next: vec![(KeyCode::Char('n'), KeyModifiers::empty())],
        previous: vec![(KeyCode::Char('p'), KeyModifiers::empty())],
        up: Vec::new(),
        down: Vec::new(),
        left: Vec::new(),
        right: Vec::new(),
        blur: vec![(KeyCode::Char('q'), KeyModifiers::empty())],
    };
    doc.set_focus_keys(keys);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('n')));
    assert_eq!(doc.focused(), Some(first));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('n')));
    assert_eq!(doc.focused(), Some(second));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('p')));
    assert_eq!(doc.focused(), Some(first));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('q')));
    assert_eq!(doc.focused(), None);
}

#[test]
fn tab_navigation_uses_dom_order_without_wrapping() {
    let doc = Document::new();
    let first = doc.create_box();
    let parent = doc.create_box();
    let nested = doc.create_box();
    doc.append_child(doc.root(), first).unwrap();
    doc.append_child(doc.root(), parent).unwrap();
    doc.append_child(parent, nested).unwrap();
    for node in [first, parent, nested] {
        doc.set_focusable(node, true).unwrap();
    }

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(first));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(parent));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(nested));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(nested));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(parent));
}

#[test]
fn tab_passes_over_a_node_that_is_not_a_tab_stop_but_it_still_takes_focus() {
    let doc = Document::new();
    let [first, skipped, last] = [(); 3].map(|_| {
        let node = doc.create_box();
        doc.append_child(doc.root(), node).unwrap();
        doc.set_focusable(node, true).unwrap();
        node
    });
    doc.set_tab_stop(skipped, false).unwrap();
    assert!(!doc.is_tab_stop(skipped).unwrap());

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(first));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(last));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(first));

    doc.focus(skipped).unwrap();
    assert_eq!(doc.focused(), Some(skipped));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(last));

    doc.set_tab_stop(skipped, true).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(skipped));
}

#[test]
fn backtab_from_none_focuses_last_focusable_node() {
    let doc = Document::new();
    let first = doc.create_box();
    let second = doc.create_box();
    doc.append_child(doc.root(), first).unwrap();
    doc.append_child(doc.root(), second).unwrap();
    doc.set_focusable(first, true).unwrap();
    doc.set_focusable(second, true).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));

    assert_eq!(doc.focused(), Some(second));
}

/// A column scroll container `height` rows tall under `parent`.
fn scroll_column(doc: &Document, parent: NodeId, height: u16) -> NodeId {
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.width(Length::Cells(10));
    style.height(Length::Cells(height));
    style.flex_shrink(0.0);
    doc.set_style(container, &style).unwrap();
    doc.append_child(parent, container).unwrap();
    container
}

/// `count` focusable one-row boxes appended to `parent`.
fn focusable_rows(doc: &Document, parent: NodeId, count: usize) -> Vec<NodeId> {
    (0..count)
        .map(|_| {
            let row = doc.create_box();
            let mut style = Style::new();
            style.height(Length::Cells(1));
            style.flex_shrink(0.0);
            doc.set_style(row, &style).unwrap();
            doc.set_focusable(row, true).unwrap();
            doc.append_child(parent, row).unwrap();
            row
        })
        .collect()
}

#[test]
fn scroll_into_view_moves_the_least_distance_that_shows_the_node() {
    let doc = Document::new();
    let container = scroll_column(&doc, doc.root(), 4);
    let rows = focusable_rows(&doc, container, 10);
    doc.compute_layout(10, 10).unwrap();

    doc.scroll_into_view(rows[2]).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 0);
    doc.scroll_into_view(rows[6]).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 3);
    doc.scroll_into_view(rows[1]).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 1);
}

#[test]
fn scroll_into_view_scrolls_every_container_around_the_node() {
    let doc = Document::new();
    let outer = scroll_column(&doc, doc.root(), 4);
    focusable_rows(&doc, outer, 3);
    let inner = scroll_column(&doc, outer, 3);
    let rows = focusable_rows(&doc, inner, 10);
    doc.compute_layout(10, 10).unwrap();

    // Row 8 at the bottom of the inner container, which sits at rows 3 to 5 of the outer one.
    doc.scroll_into_view(rows[8]).unwrap();
    assert_eq!(doc.scroll_offset(inner).y, 6);
    assert_eq!(doc.scroll_offset(outer).y, 2);
}

#[test]
fn tab_and_shift_tab_scroll_the_node_they_focus_into_view() {
    let doc = Document::new();
    let container = scroll_column(&doc, doc.root(), 4);
    let rows = focusable_rows(&doc, container, 10);
    doc.compute_layout(10, 10).unwrap();
    doc.focus(rows[3]).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(rows[4]));
    assert_eq!(doc.scroll_offset(container).y, 1);

    doc.focus(rows[1]).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(rows[0]));
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn spatial_navigation_reaches_a_node_scrolled_out_and_scrolls_it_into_view() {
    let doc = Document::new();
    let container = scroll_column(&doc, doc.root(), 4);
    let rows = focusable_rows(&doc, container, 12);
    doc.compute_layout(10, 10).unwrap();
    doc.focus(rows[0]).unwrap();

    for _ in 0..11 {
        doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));
    }
    assert_eq!(doc.focused(), Some(rows[11]));
    assert_eq!(doc.scroll_offset(container).y, 8);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Up));
    assert_eq!(doc.focused(), Some(rows[10]));
    assert_eq!(doc.scroll_offset(container).y, 8);
}

#[test]
fn a_nearer_scrolled_out_node_wins_over_a_farther_painted_one() {
    let doc = Document::new();
    let container = scroll_column(&doc, doc.root(), 4);
    let rows = focusable_rows(&doc, container, 12);
    let below = focusable_rows(&doc, doc.root(), 1)[0];
    let mut style = Style::new();
    style.width(Length::Cells(2));
    style.height(Length::Cells(1));
    style.position(Position::Absolute { x: 0, y: 5 });
    doc.set_style(below, &style).unwrap();
    doc.compute_layout(10, 10).unwrap();
    doc.focus(rows[3]).unwrap();

    // Row 4 is right below but scrolled out; the node below the container is shown but farther.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));
    assert_eq!(doc.focused(), Some(rows[4]));
    assert_ne!(doc.focused(), Some(below));
}

#[test]
fn spatial_navigation_skips_a_node_cut_off_by_a_clip() {
    let doc = Document::new();
    let clip = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Clip);
    style.width(Length::Cells(10));
    style.height(Length::Cells(4));
    doc.set_style(clip, &style).unwrap();
    doc.append_child(doc.root(), clip).unwrap();
    let rows = focusable_rows(&doc, clip, 8);
    doc.compute_layout(10, 10).unwrap();
    doc.focus(rows[3]).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Down));
    assert_eq!(doc.focused(), Some(rows[3]));
}

/// A focusable box, a focusable scroll container holding `inside` focusable rows, and a
/// focusable box after it, laid out.
fn stop_scroller_stop(inside: usize) -> (Document, NodeId, NodeId, Vec<NodeId>, NodeId) {
    let doc = Document::new();
    let column = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    doc.set_style(column, &style).unwrap();
    doc.append_child(doc.root(), column).unwrap();
    let before = focusable_rows(&doc, column, 1)[0];
    let container = scroll_column(&doc, column, 4);
    doc.set_focusable(container, true).unwrap();
    let rows = focusable_rows(&doc, container, inside);
    let after = focusable_rows(&doc, column, 1)[0];
    doc.compute_layout(10, 10).unwrap();
    (doc, before, container, rows, after)
}

#[test]
fn tab_passes_over_a_scroll_container_with_a_stop_inside() {
    let (doc, before, _, rows, after) = stop_scroller_stop(3);
    doc.focus(before).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(rows[0]));
    doc.focus(after).unwrap();
    for _ in 0..4 {
        doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    }
    assert_eq!(doc.focused(), Some(before));
}

#[test]
fn a_scroll_container_with_nothing_focusable_inside_stays_a_stop() {
    let (doc, before, container, _, after) = stop_scroller_stop(0);
    doc.focus(before).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(container));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(after));
}

#[test]
fn tab_from_a_scroll_container_focused_another_way_moves_into_it() {
    let (doc, _, container, rows, _) = stop_scroller_stop(3);
    doc.focus(container).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(rows[0]));
}

#[test]
fn focusing_from_code_leaves_the_scroll_alone() {
    let doc = Document::new();
    let container = scroll_column(&doc, doc.root(), 4);
    let rows = focusable_rows(&doc, container, 10);
    doc.compute_layout(10, 10).unwrap();
    doc.focus(rows[8]).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn spatial_navigation_chooses_nearest_focusable_node() {
    let doc = Document::new();
    let root = doc.root();
    let current = doc.create_box();
    let near_right = doc.create_box();
    let far_right = doc.create_box();
    doc.append_child(root, current).unwrap();
    doc.append_child(root, near_right).unwrap();
    doc.append_child(root, far_right).unwrap();
    for node in [current, near_right, far_right] {
        doc.set_focusable(node, true).unwrap();
    }
    set_layout(
        &doc,
        root,
        LayoutRect {
            x: 0,
            y: 0,
            width: 20,
            height: 10,
        },
    );
    set_layout(
        &doc,
        current,
        LayoutRect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        },
    );
    set_layout(
        &doc,
        near_right,
        LayoutRect {
            x: 4,
            y: 1,
            width: 2,
            height: 2,
        },
    );
    set_layout(
        &doc,
        far_right,
        LayoutRect {
            x: 10,
            y: 1,
            width: 2,
            height: 2,
        },
    );
    doc.focus(current).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));

    assert_eq!(doc.focused(), Some(near_right));
}

/// Spatial navigation reads published layout rects, so an absolute node must be
/// reachable at the position its offset puts it, not at its DOM-order flow slot.
#[test]
fn spatial_navigation_reaches_absolute_node_at_its_offset_position() {
    let doc = Document::new();
    let root = doc.root();
    let current = doc.create_box();
    let absolute = doc.create_box();

    let mut root_style = Style::new();
    root_style.align_items(AlignItems::FlexStart);
    doc.set_style(root, &root_style).unwrap();

    let mut current_style = Style::new();
    current_style.width(Length::Cells(2));
    current_style.height(Length::Cells(2));
    doc.set_style(current, &current_style).unwrap();

    let mut absolute_style = Style::new();
    absolute_style.width(Length::Cells(2));
    absolute_style.height(Length::Cells(2));
    absolute_style.position(Position::Absolute { x: 10, y: 0 });
    doc.set_style(absolute, &absolute_style).unwrap();

    doc.append_child(root, current).unwrap();
    doc.append_child(root, absolute).unwrap();
    for node in [current, absolute] {
        doc.set_focusable(node, true).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 10);
    runtime.render().unwrap();

    doc.focus(current).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));

    assert_eq!(doc.focused(), Some(absolute));
}

#[test]
fn spatial_navigation_uses_topmost_tiebreaker_and_does_not_wrap() {
    let doc = Document::new();
    let root = doc.root();
    let current = doc.create_box();
    let low = doc.create_box();
    let high = doc.create_box();
    doc.append_child(root, current).unwrap();
    doc.append_child(root, low).unwrap();
    doc.append_child(root, high).unwrap();
    for node in [current, low, high] {
        doc.set_focusable(node, true).unwrap();
    }
    set_z_index(&doc, low, 1);
    set_z_index(&doc, high, 2);
    set_layout(
        &doc,
        root,
        LayoutRect {
            x: 0,
            y: 0,
            width: 20,
            height: 10,
        },
    );
    set_layout(
        &doc,
        current,
        LayoutRect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        },
    );
    for node in [low, high] {
        set_layout(
            &doc,
            node,
            LayoutRect {
                x: 4,
                y: 1,
                width: 2,
                height: 2,
            },
        );
    }
    doc.focus(current).unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));
    assert_eq!(doc.focused(), Some(high));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Right));
    assert_eq!(doc.focused(), Some(high));
}

#[test]
fn focus_and_blur_events_bubble_with_relation() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, child).unwrap();
    doc.set_focusable(child, true).unwrap();

    let focus_calls = Arc::new(Mutex::new(Vec::new()));
    for node in [root, parent, child] {
        let calls = focus_calls.clone();
        doc.on_focus(node, move |event| {
            calls.lock().unwrap().push((
                event.target(),
                event.current_target(),
                event.phase(),
                event.relation(),
            ));
        })
        .unwrap();
    }

    let blur_calls = Arc::new(Mutex::new(Vec::new()));
    for node in [root, parent, child] {
        let calls = blur_calls.clone();
        doc.on_blur(node, move |event| {
            calls.lock().unwrap().push((
                event.target(),
                event.current_target(),
                event.phase(),
                event.relation(),
            ));
        })
        .unwrap();
    }

    doc.focus(child).unwrap();
    doc.blur();

    let expected = vec![
        (
            child,
            child,
            EventPhase::Target,
            FocusEventRelation::SelfNode,
        ),
        (
            child,
            parent,
            EventPhase::Bubble,
            FocusEventRelation::Descendant,
        ),
        (
            child,
            root,
            EventPhase::Bubble,
            FocusEventRelation::Descendant,
        ),
    ];
    assert_eq!(*focus_calls.lock().unwrap(), expected);
    assert_eq!(*blur_calls.lock().unwrap(), expected);
}

#[test]
fn stop_propagation_prevents_focus_event_from_reaching_ancestors() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, child).unwrap();
    doc.set_focusable(child, true).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));
    let child_calls = calls.clone();
    doc.on_focus(child, move |event| {
        child_calls.lock().unwrap().push("child");
        event.stop_propagation();
    })
    .unwrap();

    let parent_calls = calls.clone();
    doc.on_focus(parent, move |_| {
        parent_calls.lock().unwrap().push("parent");
    })
    .unwrap();

    let root_calls = calls.clone();
    doc.on_focus(root, move |_| {
        root_calls.lock().unwrap().push("root");
    })
    .unwrap();

    doc.focus(child).unwrap();

    assert_eq!(*calls.lock().unwrap(), vec!["child"]);
}

#[test]
fn focus_state_is_cleared_when_focused_node_is_removed() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();
    doc.append_child(root, child).unwrap();
    doc.set_focusable(child, true).unwrap();
    doc.focus(child).unwrap();

    doc.remove_node(child).unwrap();

    assert_eq!(doc.focused(), None);
    assert_eq!(
        doc.is_focusable(child),
        Err(TuidomError::NodeNotFound { id: child })
    );
}

#[test]
fn registering_listener_on_missing_node_returns_error() {
    let doc = Document::new();
    let result = doc.on_key_press(NodeId::new(999), |_| {});
    assert!(matches!(result, Err(TuidomError::NodeNotFound { .. })));
}

#[test]
fn targeted_event_bubbles_from_target_to_root() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, child).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));
    for node in [root, parent, child] {
        let calls_for_handler = calls.clone();
        doc.on_key_press(node, move |event| {
            calls_for_handler
                .lock()
                .unwrap()
                .push((event.current_target(), event.phase()));
        })
        .unwrap();
    }

    let mut event = key_event();
    doc.dispatch_key_press_to(child, &mut event);

    assert_eq!(
        *calls.lock().unwrap(),
        vec![
            (child, EventPhase::Target),
            (parent, EventPhase::Bubble),
            (root, EventPhase::Bubble),
        ]
    );
    assert_eq!(event.target(), child);
}

#[test]
fn stop_propagation_prevents_ancestor_dispatch_after_current_node() {
    let doc = Document::new();
    let root = doc.root();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(root, parent).unwrap();
    doc.append_child(parent, child).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));

    let calls_for_child = calls.clone();
    doc.on_key_press(child, move |_| {
        calls_for_child.lock().unwrap().push("child");
    })
    .unwrap();

    let calls_for_parent_first = calls.clone();
    doc.on_key_press(parent, move |event| {
        calls_for_parent_first.lock().unwrap().push("parent-first");
        event.stop_propagation();
    })
    .unwrap();

    let calls_for_parent_second = calls.clone();
    doc.on_key_press(parent, move |_| {
        calls_for_parent_second
            .lock()
            .unwrap()
            .push("parent-second");
    })
    .unwrap();

    let calls_for_root = calls.clone();
    doc.on_key_press(root, move |_| {
        calls_for_root.lock().unwrap().push("root");
    })
    .unwrap();

    let mut event = key_event();
    doc.dispatch_key_press_to(child, &mut event);

    assert_eq!(
        *calls.lock().unwrap(),
        vec!["child", "parent-first", "parent-second"]
    );
    assert!(event.propagation_stopped());
}

#[test]
fn key_prevent_default_does_not_stop_propagation() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();
    doc.append_child(root, child).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));

    let child_calls = calls.clone();
    doc.on_key_press(child, move |event| {
        child_calls.lock().unwrap().push("child");
        event.prevent_default();
    })
    .unwrap();

    let root_calls = calls.clone();
    doc.on_key_press(root, move |_| {
        root_calls.lock().unwrap().push("root");
    })
    .unwrap();

    let mut event = key_event();
    doc.dispatch_key_press_to(child, &mut event);

    assert_eq!(*calls.lock().unwrap(), vec!["child", "root"]);
    assert!(event.default_prevented());
    assert!(!event.propagation_stopped());
}

#[test]
fn resize_listener_is_document_level() {
    let doc = Document::new();
    let seen = Arc::new(Mutex::new(None));
    let seen_for_handler = seen.clone();

    doc.on_resize(move |event| {
        *seen_for_handler.lock().unwrap() = Some((event.width, event.height));
    });

    doc.dispatch_resize(ResizeEvent {
        width: 80,
        height: 24,
    });

    assert_eq!(*seen.lock().unwrap(), Some((80, 24)));
}

#[test]
fn mouse_button_listeners_dispatch_by_event_type() {
    let doc = Document::new();
    let root = doc.root();
    let calls = Arc::new(Mutex::new(Vec::new()));

    let calls_for_down = calls.clone();
    doc.on_mouse_down(root, move |event| {
        calls_for_down
            .lock()
            .unwrap()
            .push(("down", event.x, event.y, event.button));
    })
    .unwrap();

    let calls_for_up = calls.clone();
    doc.on_mouse_up(root, move |event| {
        calls_for_up
            .lock()
            .unwrap()
            .push(("up", event.x, event.y, event.button));
    })
    .unwrap();

    let calls_for_click = calls.clone();
    doc.on_click(root, move |event| {
        calls_for_click
            .lock()
            .unwrap()
            .push(("click", event.x, event.y, event.button));
    })
    .unwrap();

    let mut down = MouseEvent::new(3, 4, MouseButton::Left);
    doc.dispatch_mouse_down_to(root, &mut down);
    let mut up = MouseEvent::new(3, 4, MouseButton::Left);
    doc.dispatch_mouse_up_to(root, &mut up);
    let mut click = MouseEvent::new(3, 4, MouseButton::Left);
    doc.dispatch_click_to(root, &mut click);

    assert_eq!(
        *calls.lock().unwrap(),
        vec![
            ("down", 3, 4, MouseButton::Left),
            ("up", 3, 4, MouseButton::Left),
            ("click", 3, 4, MouseButton::Left),
        ]
    );
}

#[test]
fn wheel_listener_dispatches_wheel_event() {
    let doc = Document::new();
    let root = doc.root();
    let seen = Arc::new(Mutex::new(None));
    let seen_for_handler = seen.clone();

    doc.on_wheel(root, move |event| {
        *seen_for_handler.lock().unwrap() = Some((
            event.x,
            event.y,
            event.delta,
            event.target(),
            event.current_target(),
            event.phase(),
        ));
    })
    .unwrap();

    let mut event = WheelEvent::new(5, 6, -1);
    doc.dispatch_wheel_to(root, &mut event);

    assert_eq!(
        *seen.lock().unwrap(),
        Some((5, 6, -1, root, root, EventPhase::Target))
    );
}

#[test]
fn tree_ops() {
    let doc = Document::new();

    let root = doc.create_box();
    let child1 = doc.create_text("one");
    let child2 = doc.create_text("two");
    let child3 = doc.create_text("three");

    // append
    doc.append_child(root, child1).unwrap();
    doc.append_child(root, child2).unwrap();
    assert_eq!(doc.children(root), vec![child1, child2]);

    // insert_before
    doc.insert_before(root, child3, child2).unwrap();
    assert_eq!(doc.children(root), vec![child1, child3, child2]);

    // insert_before moving from another parent
    let other = doc.create_box();
    let anchor = doc.create_text("anchor");
    doc.append_child(other, anchor).unwrap();
    doc.insert_before(other, child3, anchor).unwrap();
    assert_eq!(doc.children(root), vec![child1, child2]);
    assert_eq!(doc.children(other), vec![child3, anchor]);

    assert_eq!(doc.parent(child3), Some(other));
}

#[test]
fn append_child_reparents_without_stale_reference() {
    let doc = Document::new();
    let first_parent = doc.create_box();
    let second_parent = doc.create_box();
    let child = doc.create_text("child");

    doc.append_child(first_parent, child).unwrap();
    doc.append_child(second_parent, child).unwrap();

    assert!(doc.children(first_parent).is_empty());
    assert_eq!(doc.children(second_parent), vec![child]);
    assert_eq!(doc.parent(child), Some(second_parent));
}

#[test]
fn append_child_does_not_duplicate_existing_child() {
    let doc = Document::new();
    let parent = doc.create_box();
    let child = doc.create_text("child");

    doc.append_child(parent, child).unwrap();
    doc.append_child(parent, child).unwrap();

    assert_eq!(doc.children(parent), vec![child]);
    assert_eq!(doc.parent(child), Some(parent));
}

#[test]
fn insert_before_reorders_existing_child_without_duplicate() {
    let doc = Document::new();
    let parent = doc.create_box();
    let first = doc.create_text("first");
    let second = doc.create_text("second");
    let third = doc.create_text("third");

    doc.append_child(parent, first).unwrap();
    doc.append_child(parent, second).unwrap();
    doc.append_child(parent, third).unwrap();
    doc.insert_before(parent, third, first).unwrap();

    assert_eq!(doc.children(parent), vec![third, first, second]);
    assert_eq!(doc.parent(third), Some(parent));
}

#[test]
fn cycle_attempt_returns_error_and_does_not_mutate() {
    let doc = Document::new();
    let ancestor = doc.create_box();
    let child = doc.create_box();

    doc.append_child(ancestor, child).unwrap();

    let err = doc.append_child(child, ancestor).unwrap_err();
    assert_eq!(
        err,
        TuidomError::TreeCycle {
            parent: child,
            child: ancestor,
        }
    );
    assert_eq!(doc.children(ancestor), vec![child]);
    assert!(doc.children(child).is_empty());
    assert_eq!(doc.parent(ancestor), None);
    assert_eq!(doc.parent(child), Some(ancestor));
}

#[test]
fn invalid_node_error_does_not_partially_mutate_tree() {
    let doc = Document::new();
    let parent = doc.create_box();
    let child = doc.create_text("child");
    let missing = NodeId::new(999);

    assert_eq!(
        doc.append_child(parent, missing),
        Err(TuidomError::NodeNotFound { id: missing })
    );
    assert!(doc.children(parent).is_empty());

    assert_eq!(
        doc.append_child(missing, child),
        Err(TuidomError::NodeNotFound { id: missing })
    );
    assert_eq!(doc.parent(child), None);
}

#[test]
fn insert_before_invalid_parent_does_not_detach_child() {
    let doc = Document::new();
    let parent = doc.create_box();
    let child = doc.create_text("child");
    let missing = NodeId::new(999);

    doc.append_child(parent, child).unwrap();

    assert_eq!(
        doc.insert_before(missing, child, child),
        Err(TuidomError::NodeNotFound { id: missing })
    );
    assert_eq!(doc.children(parent), vec![child]);
    assert_eq!(doc.parent(child), Some(parent));
}

#[test]
fn inserting_before_a_node_that_is_not_a_child_returns_error_without_mutation() {
    let doc = Document::new();
    let old_parent = doc.create_box();
    let parent = doc.create_box();
    let child = doc.create_text("child");
    let kept = doc.create_text("kept");
    let stranger = doc.create_text("stranger");
    let missing = NodeId::new(999);
    doc.append_child(old_parent, child).unwrap();
    doc.append_child(parent, kept).unwrap();

    for sibling in [stranger, parent, child] {
        assert_eq!(
            doc.insert_before(parent, child, sibling),
            Err(TuidomError::NotAChild {
                parent,
                child: sibling,
            })
        );
    }
    assert_eq!(
        doc.insert_before(parent, child, missing),
        Err(TuidomError::NodeNotFound { id: missing })
    );

    assert_eq!(doc.children(old_parent), vec![child]);
    assert_eq!(doc.children(parent), vec![kept]);
    assert_eq!(doc.parent(child), Some(old_parent));
}

#[test]
fn inserting_a_child_before_itself_keeps_the_order() {
    let doc = Document::new();
    let parent = doc.create_box();
    let first = doc.create_text("first");
    let second = doc.create_text("second");
    doc.append_child(parent, first).unwrap();
    doc.append_child(parent, second).unwrap();

    doc.insert_before(parent, first, first).unwrap();
    assert_eq!(doc.children(parent), vec![first, second]);
    assert_eq!(doc.layout_children(parent), vec![first, second]);
    assert_eq!(doc.parent(first), Some(parent));
}

#[test]
fn remove_subtree() {
    let doc = Document::new();

    let root = doc.create_box();
    let child = doc.create_box();
    let grandchild = doc.create_text("deep");

    doc.append_child(root, child).unwrap();
    doc.append_child(child, grandchild).unwrap();

    doc.remove_node(child).unwrap();

    // grandchild is also gone
    assert!(doc.node(child).is_none());
    assert!(doc.node(grandchild).is_none());
    assert!(doc.children(root).is_empty());
}

#[test]
fn remove_subtree_removes_attached_listeners() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();
    let grandchild = doc.create_text("deep");

    doc.append_child(root, child).unwrap();
    doc.append_child(child, grandchild).unwrap();
    doc.on_key_press(child, |_| {}).unwrap();
    doc.on_key_press(grandchild, |_| {}).unwrap();
    assert_eq!(targeted_listener_count(&doc), 2);

    doc.remove_node(child).unwrap();

    assert_eq!(targeted_listener_count(&doc), 0);
}

#[test]
fn remove_subtree_removes_active_animations() {
    let doc = Document::new();
    let root = doc.root();
    let child = doc.create_box();

    doc.append_child(root, child).unwrap();
    doc.set_transition(
        child,
        TransitionConfig::new(
            TransitionProperty::Opacity,
            Duration::from_secs(60),
            Easing::Linear,
        ),
    )
    .unwrap();
    doc.update_style(child, |style| style.opacity(0.0)).unwrap();
    assert!(lock::mutex(&doc.inner.animation).has_active());

    doc.remove_node(child).unwrap();

    assert!(!lock::mutex(&doc.inner.animation).has_active());
}

#[test]
fn remove_node_frees_a_node_that_was_never_attached() {
    let doc = Document::new();
    let before = doc.node_count();
    let node = doc.create_box();
    let child = doc.create_text("child");
    doc.append_child(node, child).unwrap();

    doc.remove_node(node).unwrap();

    assert_eq!(doc.node_count(), before);
    assert_eq!(doc.layout_node_count(), 1);
}

#[test]
fn remove_node_takes_an_attached_node_out_of_its_parent() {
    let doc = Document::new();
    let kept = doc.create_text("kept");
    let removed = doc.create_text("removed");
    doc.append_child(doc.root(), kept).unwrap();
    doc.append_child(doc.root(), removed).unwrap();

    doc.remove_node(removed).unwrap();

    assert_eq!(doc.children(doc.root()), vec![kept]);
    assert_eq!(doc.layout_children(doc.root()), vec![kept]);
    assert!(doc.node(removed).is_none());
}

#[test]
fn remove_node_refuses_the_root_and_a_dead_id() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.remove_node(node).unwrap();

    assert_eq!(
        doc.remove_node(node),
        Err(TuidomError::NodeNotFound { id: node })
    );
    assert_eq!(
        doc.remove_node(doc.root()),
        Err(TuidomError::CannotRemoveRoot { id: doc.root() })
    );
}

#[test]
fn remove_node_settles_focus_and_selection() {
    let doc = Document::new();
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let text = doc.create_text("selected");
    doc.append_child(modal, text).unwrap();
    let background = focusable_child(&doc, doc.root());
    focusable_child(&doc, modal);
    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    let point = |offset| SelectionPoint { node: text, offset };
    doc.set_selection_state(Some(SelectionState {
        boundary: modal,
        anchor: point(0),
        focus: point(3),
    }));

    doc.remove_node(modal).unwrap();

    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(doc.focused(), Some(background));
    assert_eq!(doc.selection(), None);
}

#[test]
fn a_focus_handler_may_remove_the_parent_of_a_node_being_removed() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let modal = stacking_context_box(&doc);
    doc.append_child(parent, modal).unwrap();
    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    let handler_doc = doc.clone();
    doc.on_focus(background, move |_| {
        handler_doc.remove_node(parent).unwrap();
    })
    .unwrap();

    assert_eq!(doc.remove_node(modal), Ok(()));
    assert!(doc.node(parent).is_none());
}

#[test]
fn a_selection_handler_may_remove_the_parent_of_a_node_being_removed() {
    let doc = Document::new();
    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let text = doc.create_text("selected");
    doc.append_child(parent, text).unwrap();
    let point = |offset| SelectionPoint { node: text, offset };
    doc.set_selection_state(Some(SelectionState {
        boundary: parent,
        anchor: point(0),
        focus: point(3),
    }));
    // The boundary stays; removing the text is what ends the selection.
    let handler_doc = doc.clone();
    doc.on_selection_change(move |_| {
        handler_doc.remove_node(parent).unwrap();
    });

    assert_eq!(doc.remove_node(text), Ok(()));
    assert!(doc.node(parent).is_none());
}

/// The names of the places the document keeps something for `node`.
fn kept_for(doc: &Document, node: NodeId) -> Vec<&'static str> {
    let inner = &doc.inner;
    let (transition, animation, frames) = lock::mutex(&inner.animation).tracked(node);
    let contexts = lock::mutex(&inner.focus_contexts);
    let selection = *lock::mutex(&inner.selection);
    [
        ("nodes", inner.nodes.contains_key(&node)),
        (
            "focusable_nodes",
            lock::mutex(&inner.focusable_nodes).contains(&node),
        ),
        (
            "skipped_by_tab",
            lock::mutex(&inner.skipped_by_tab).contains(&node),
        ),
        (
            "pseudo_styles",
            lock::mutex(&inner.pseudo_styles).contains_key(&node),
        ),
        (
            "active_node",
            *lock::mutex(&inner.active_node) == Some(node),
        ),
        (
            "disabled_nodes",
            lock::mutex(&inner.disabled_nodes).contains(&node),
        ),
        ("focus_context", contexts.contains(node)),
        (
            "focused",
            contexts
                .nested_nodes()
                .iter()
                .any(|&context| contexts.focused_in(context) == Some(node)),
        ),
        (
            "layout",
            doc.layout_mapping_snapshot()
                .iter()
                .any(|(id, _)| *id == node),
        ),
        (
            "layout_snapshot",
            lock::rw_read(&inner.layout_snapshot).contains_key(&node),
        ),
        (
            "reported_sizes",
            lock::mutex(&inner.reported_sizes).contains_key(&node),
        ),
        (
            "half_block_images",
            lock::mutex(&inner.half_block_images).contains_key(&node),
        ),
        (
            "image_ids",
            lock::mutex(&inner.image_ids).0.contains_key(&node),
        ),
        (
            "scroll_offsets",
            lock::mutex(&inner.scroll_offsets).contains_key(&node),
        ),
        (
            "follow_ends",
            lock::mutex(&inner.follow_ends).contains_key(&node),
        ),
        (
            "scroll_requests",
            lock::mutex(&inner.scroll_requests).contains_key(&node),
        ),
        (
            "scroll_activity",
            lock::mutex(&inner.scroll_activity).contains_key(&node),
        ),
        (
            "scrollbar_grab",
            *lock::mutex(&inner.scrollbar_grab) == Some(node),
        ),
        (
            "selection",
            selection.is_some_and(|state| {
                [state.boundary, state.anchor.node, state.focus.node].contains(&node)
            }),
        ),
        (
            "targeted_listeners",
            lock::mutex(&inner.targeted_listeners)
                .keys()
                .any(|(id, _)| *id == node),
        ),
        ("transition", transition),
        ("animation", animation),
        ("frames", frames),
    ]
    .into_iter()
    .filter_map(|(name, held)| held.then_some(name))
    .collect()
}

/// Puts an entry for `node` in every place that keeps one for any number of nodes. Those only a
/// frame fills are written directly, since an unattached node is never drawn.
fn keep_state_for(doc: &Document, node: NodeId) {
    doc.set_focusable(node, true).unwrap();
    doc.set_tab_stop(node, false).unwrap();
    doc.set_focus_style(node, &Style::new()).unwrap();
    doc.on_key_press(node, |_| {}).unwrap();
    doc.on_size_change(node, |_| {}).unwrap();
    doc.set_transition(
        node,
        TransitionConfig::new(
            TransitionProperty::Opacity,
            Duration::from_secs(60),
            Easing::Linear,
        ),
    )
    .unwrap();
    doc.update_style(node, |style| style.opacity(0.5)).unwrap();
    doc.animate(
        node,
        KeyframeAnimation::from_to(
            Duration::from_secs(60),
            [AnimatableProperty::Opacity(0.0)],
            [AnimatableProperty::Opacity(1.0)],
        ),
    )
    .unwrap();

    let inner = &doc.inner;
    let image = Arc::new(ImageData::from_rgba(1, 1, vec![0; 4]).unwrap());
    let fitting = ImageFitting {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        source: (0, 0, 1, 1),
    };
    lock::rw_write(&inner.layout_snapshot).insert(node, NodeLayout::default());
    lock::mutex(&inner.reported_sizes).insert(node, Some((1, 1)));
    lock::mutex(&inner.half_block_images)
        .insert(node, HalfBlockImage::for_fitting(None, &image, fitting));
    lock::mutex(&inner.image_ids).0.insert(
        node,
        NumberedImage {
            image,
            size: (1, 1),
            source: (0, 0, 1, 1),
            cell: (1, 1),
            drawing: ImageDrawing::Placeholders,
            id: 1,
        },
    );
    lock::mutex(&inner.scroll_offsets).insert(node, ScrollOffset { x: 0, y: 1 });
    lock::mutex(&inner.follow_ends).insert(node, 1);
    lock::mutex(&inner.scroll_requests).insert(node, ScrollOffset { x: 0, y: 1 });
    lock::mutex(&inner.scroll_activity).insert(node, Instant::now());
}

#[test]
fn removing_a_node_frees_everything_kept_for_its_subtree() {
    for attached in [true, false] {
        let doc = Document::new();
        let before = doc.node_count();
        let parent = stacking_context_box(&doc);
        let child = doc.create_frames(["a", "b"], Duration::from_millis(100));
        doc.append_child(parent, child).unwrap();
        if attached {
            doc.append_child(doc.root(), parent).unwrap();
        }
        keep_state_for(&doc, parent);
        keep_state_for(&doc, child);
        doc.push_focus_context(parent).unwrap();
        lock::mutex(&doc.inner.focus_contexts)
            .active_mut(&[])
            .focused = Some(child);
        for node in [parent, child] {
            doc.set_disabled(node, true).unwrap();
        }
        *lock::mutex(&doc.inner.active_node) = Some(child);
        *lock::mutex(&doc.inner.scrollbar_grab) = Some(child);
        lock::mutex(&doc.inner.focus_contexts)
            .active_mut(&[])
            .focused = Some(child);
        let point = |offset| SelectionPoint {
            node: child,
            offset,
        };
        *lock::mutex(&doc.inner.selection) = Some(SelectionState {
            boundary: parent,
            anchor: point(0),
            focus: point(1),
        });

        let shared = [
            "nodes",
            "focusable_nodes",
            "skipped_by_tab",
            "pseudo_styles",
            "disabled_nodes",
            "layout",
            "layout_snapshot",
            "reported_sizes",
            "half_block_images",
            "image_ids",
            "scroll_offsets",
            "follow_ends",
            "scroll_requests",
            "scroll_activity",
            "targeted_listeners",
            "transition",
            "animation",
        ];
        for node in [parent, child] {
            let kept = kept_for(&doc, node);
            for name in shared {
                assert!(kept.contains(&name), "{name} missing, attached: {attached}");
            }
        }
        for name in ["focus_context", "selection"] {
            assert!(kept_for(&doc, parent).contains(&name), "{name}");
        }
        for name in [
            "active_node",
            "focused",
            "scrollbar_grab",
            "selection",
            "frames",
        ] {
            assert!(kept_for(&doc, child).contains(&name), "{name}");
        }

        doc.remove_node(parent).unwrap();

        for node in [parent, child] {
            assert_eq!(kept_for(&doc, node), Vec::<&str>::new());
        }
        assert_eq!(doc.node_count(), before);
    }
}

#[test]
fn is_descendant_of() {
    let doc = Document::new();

    let a = doc.create_box();
    let b = doc.create_box();
    let c = doc.create_text("deep");

    doc.append_child(a, b).unwrap();
    doc.append_child(b, c).unwrap();

    assert!(doc.is_descendant_of(c, a));
    assert!(doc.is_descendant_of(c, b));
    assert!(doc.is_descendant_of(b, a));
    assert!(!doc.is_descendant_of(a, c));
    assert!(!doc.is_descendant_of(a, a)); // not its own descendant
}

#[test]
fn insert_before_preserves_children() {
    let doc = Document::new();

    let a = doc.create_box();
    let b = doc.create_box();
    let child = doc.create_box();
    let grandchild = doc.create_text("deep");

    doc.append_child(a, child).unwrap();
    doc.append_child(child, grandchild).unwrap();

    // Move child (with grandchild) from a to b
    doc.append_child(b, child).unwrap();

    assert_eq!(doc.parent(child), Some(b));
    assert_eq!(doc.parent(grandchild), Some(child));
    assert!(doc.children(a).is_empty());
    assert_eq!(doc.children(b), vec![child]);
}

#[test]
fn document_has_permanent_root() {
    let doc = Document::new();
    let root = doc.root();

    assert!(doc.node(root).is_some());
    assert_eq!(doc.parent(root), None);
    assert_eq!(doc.layout_node_count(), 1);

    let parent = doc.create_box();
    assert_eq!(
        doc.append_child(parent, root),
        Err(TuidomError::CannotReparentRoot { id: root })
    );
    assert_eq!(doc.parent(root), None);
}

#[test]
fn document_root_defaults_to_full_viewport_size() {
    let doc = Document::new();
    let normal_node = doc.create_box();

    let root_style = doc.resolved_style(doc.root()).unwrap();
    let normal_style = doc.resolved_style(normal_node).unwrap();

    assert_eq!(root_style.width, Length::Percent(100.0));
    assert_eq!(root_style.height, Length::Percent(100.0));
    assert_eq!(normal_style.width, Length::Auto);
    assert_eq!(normal_style.height, Length::Auto);
}

// ---------------------------------------------------------------------------
// Anchored positioning
// ---------------------------------------------------------------------------

fn anchored_to(anchor: NodeId, x: AnchorAxis, y: AnchorAxis) -> Style {
    let mut style = Style::new();
    style.position(Position::Anchored(Anchored::new(anchor, x, y)));
    style
}

fn adaptive_below(target: PlacementTarget) -> Style {
    let mut style = Style::new();
    let adaptive = Adaptive::new(
        target,
        AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
        AnchorAxis::new(AnchorEdge::End, AnchorEdge::Start),
    );
    style.position(Position::Adaptive(adaptive.flip_y().clamp_x()));
    style
}

#[test]
fn adaptive_placement_flips_with_the_anchor_in_the_same_layout_pass() {
    let doc = Document::new();
    let anchor = doc.create_box();
    let mut anchor_style = Style::new();
    anchor_style.position(Position::Absolute { x: 8, y: 5 });
    anchor_style.width(Length::Cells(2));
    anchor_style.height(Length::Cells(1));
    doc.set_style(anchor, &anchor_style).unwrap();
    doc.append_child(doc.root(), anchor).unwrap();
    let popup = doc.create_box();
    let mut style = adaptive_below(PlacementTarget::Node(anchor));
    style.width(Length::Cells(4));
    style.height(Length::Cells(2));
    doc.set_style(popup, &style).unwrap();
    doc.append_child(doc.root(), popup).unwrap();

    doc.compute_layout(10, 6).unwrap();
    assert_eq!((rect_of(&doc, popup).x, rect_of(&doc, popup).y), (6, 3));

    doc.compute_layout(10, 10).unwrap();
    assert_eq!((rect_of(&doc, popup).x, rect_of(&doc, popup).y), (6, 6));
}

#[test]
fn adaptive_placement_at_a_cell_flips_and_clamps() {
    let doc = Document::new();
    let popup = doc.create_box();
    let mut style = adaptive_below(PlacementTarget::Cell { x: 9, y: 5 });
    style.width(Length::Cells(3));
    style.height(Length::Cells(2));
    doc.set_style(popup, &style).unwrap();
    doc.append_child(doc.root(), popup).unwrap();
    doc.compute_layout(10, 6).unwrap();
    assert_eq!((rect_of(&doc, popup).x, rect_of(&doc, popup).y), (7, 3));
}

#[test]
fn adaptive_placement_flips_left_of_a_node_near_the_right_edge() {
    let doc = Document::new();
    let anchor = doc.create_box();
    let mut anchor_style = Style::new();
    anchor_style.position(Position::Absolute { x: 8, y: 4 });
    anchor_style.width(Length::Cells(2));
    anchor_style.height(Length::Cells(1));
    doc.set_style(anchor, &anchor_style).unwrap();
    doc.append_child(doc.root(), anchor).unwrap();
    let popup = doc.create_box();
    let mut style = Style::new();
    let adaptive = Adaptive::new(
        PlacementTarget::Node(anchor),
        AnchorAxis::new(AnchorEdge::End, AnchorEdge::Start),
        AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
    );
    style.position(Position::Adaptive(adaptive.flip_x().clamp_y()));
    style.width(Length::Cells(3));
    style.height(Length::Cells(3));
    doc.set_style(popup, &style).unwrap();
    doc.append_child(doc.root(), popup).unwrap();
    doc.compute_layout(10, 6).unwrap();
    assert_eq!((rect_of(&doc, popup).x, rect_of(&doc, popup).y), (5, 3));
}

#[test]
fn adaptive_placement_does_not_cover_the_anchor_when_neither_side_fits() {
    let doc = Document::new();
    let anchor = doc.create_box();
    let mut anchor_style = Style::new();
    anchor_style.position(Position::Absolute { x: 1, y: 4 });
    anchor_style.width(Length::Cells(1));
    anchor_style.height(Length::Cells(1));
    doc.set_style(anchor, &anchor_style).unwrap();
    doc.append_child(doc.root(), anchor).unwrap();
    let popup = doc.create_box();
    let mut style = adaptive_below(PlacementTarget::Node(anchor));
    style.width(Length::Cells(2));
    style.height(Length::Cells(8));
    doc.set_style(popup, &style).unwrap();
    doc.append_child(doc.root(), popup).unwrap();
    doc.compute_layout(10, 10).unwrap();
    assert_eq!(rect_of(&doc, popup).y, 5);
}

/// Right of the anchor, top edges aligned.
fn beside(anchor: NodeId) -> Style {
    anchored_to(
        anchor,
        AnchorAxis::new(AnchorEdge::End, AnchorEdge::Start),
        AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
    )
}

/// Under the anchor, left edges aligned.
fn below(anchor: NodeId) -> Style {
    anchored_to(
        anchor,
        AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
        AnchorAxis::new(AnchorEdge::End, AnchorEdge::Start),
    )
}

fn add_text(doc: &Document, parent: NodeId, text: &str, style: &Style) -> NodeId {
    let node = doc.create_text(text);
    doc.set_style(node, style).unwrap();
    doc.append_child(parent, node).unwrap();
    node
}

fn text_at(runtime: &HeadlessRuntime, x: Range<i32>, y: i32) -> String {
    x.map(|x| runtime.cell(x, y).unwrap().text).collect()
}

fn has_layout(doc: &Document, node: NodeId) -> bool {
    doc.node(node).is_some_and(|view| view.layout.is_some())
}

#[test]
fn an_anchored_node_draws_beside_its_anchor_and_follows_a_scroll_in_the_same_frame() {
    let (doc, container, lines) = scrolling_column();
    let tip = add_text(&doc, doc.root(), "tip", &beside(lines[1]));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();

    let placed = LayoutRect {
        x: 5,
        y: 1,
        width: 3,
        height: 1,
    };
    assert_eq!(rect_of(&doc, tip), placed);
    assert_eq!(text_at(&runtime, 5..8, 1), "tip");
    assert_eq!(doc.node_at(6, 1), Some(tip));
    assert_eq!(doc.visible_rect(tip), Some(placed));

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();
    assert_eq!(rect_of(&doc, tip), LayoutRect { y: 0, ..placed });
    assert_eq!(text_at(&runtime, 5..8, 0), "tip");
}

#[test]
fn anchor_edges_line_up_on_each_axis() {
    let doc = Document::new();
    let anchor = doc.create_box();
    let mut anchor_style = Style::new();
    anchor_style.position(Position::Absolute { x: 10, y: 5 });
    anchor_style.width(Length::Cells(6));
    anchor_style.height(Length::Cells(3));
    doc.set_style(anchor, &anchor_style).unwrap();
    doc.append_child(doc.root(), anchor).unwrap();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    use AnchorEdge::{Center, End, Start};
    let cases = [
        // Below, left edges aligned.
        ((Start, Start, 0), (End, Start, 0), (10, 8)),
        // Above, right edges aligned.
        ((End, End, 0), (Start, End, 0), (13, 3)),
        // Centered on both axes: 11.5 and 5.5 round toward the start.
        ((Center, Center, 0), (Center, Center, 0), (11, 5)),
        // Offsets apply after lining up.
        ((End, Start, 1), (Start, Start, -1), (17, 4)),
    ];
    for ((xa, xo, dx), (ya, yo, dy), expected) in cases {
        let mut style = anchored_to(
            anchor,
            AnchorAxis::new(xa, xo).offset(dx),
            AnchorAxis::new(ya, yo).offset(dy),
        );
        style.width(Length::Cells(3));
        style.height(Length::Cells(2));
        doc.set_style(node, &style).unwrap();
        doc.compute_layout(30, 12).unwrap();

        let rect = rect_of(&doc, node);
        assert_eq!(
            (rect.x, rect.y),
            expected,
            "x {xa:?}/{xo:?}, y {ya:?}/{yo:?}"
        );
        assert_eq!((rect.width, rect.height), (3, 2));
    }
}

#[test]
fn an_anchored_nodes_subtree_moves_with_it() {
    let (doc, _, lines) = scrolling_column();
    let tip = doc.create_box();
    let mut style = below(lines[1]);
    style.padding(EdgeInsets::all(1));
    doc.set_style(tip, &style).unwrap();
    doc.append_child(doc.root(), tip).unwrap();
    let label = add_text(&doc, tip, "hi", &Style::new());
    doc.compute_layout(10, 4).unwrap();

    let tip_rect = rect_of(&doc, tip);
    assert_eq!((tip_rect.x, tip_rect.y), (0, 2));
    let label_rect = rect_of(&doc, label);
    assert_eq!((label_rect.x, label_rect.y), (1, 3));
}

#[test]
fn an_anchored_node_inside_a_scroller_lands_beside_an_anchor_in_another() {
    let (doc, outer, inner, inner_lines) = scroller_in_a_scroller();
    let tip = add_text(&doc, outer, "tip", &beside(inner_lines[3]));
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);

    // Both offsets move the anchor; only the outer one moves the tip's own context.
    for (outer_y, inner_y, row) in [(0, 2, 1), (1, 2, 0), (0, 3, 0)] {
        doc.scroll_to(outer, 0, outer_y).unwrap();
        doc.scroll_to(inner, 0, inner_y).unwrap();
        runtime.render().unwrap();

        let anchor = doc.screen_rect(inner_lines[3]).unwrap();
        assert_eq!(anchor.y, row);
        let x = anchor.x + i32::from(anchor.width);
        assert_eq!(
            doc.screen_rect(tip),
            Some(LayoutRect {
                x,
                y: row,
                width: 3,
                height: 1,
            }),
            "outer {outer_y}, inner {inner_y}"
        );
        assert_eq!(text_at(&runtime, x..x + 3, row), "tip");
    }
}

#[test]
fn an_anchor_scrolled_out_of_view_hides_its_anchored_node() {
    let (doc, container, lines) = scrolling_column();
    let tip = doc.create_box();
    doc.set_style(tip, &beside(lines[1])).unwrap();
    doc.append_child(doc.root(), tip).unwrap();
    let label = add_text(&doc, tip, "tip", &Style::new());
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();
    assert!(has_layout(&doc, tip));

    doc.scroll_to(container, 0, 2).unwrap();
    runtime.render().unwrap();
    assert!(!has_layout(&doc, tip));
    assert!(!has_layout(&doc, label));
    assert_eq!(doc.visible_rect(tip), None);
    assert_eq!(text_at(&runtime, 5..8, 1), "   ");

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();
    assert_eq!(rect_of(&doc, label).y, 0);
}

#[test]
fn an_anchored_node_without_a_laid_out_anchor_is_left_out() {
    let (doc, _, lines) = scrolling_column();
    let tip = doc.create_box();
    doc.append_child(doc.root(), tip).unwrap();
    let label = add_text(&doc, tip, "tip", &Style::new());
    let place_against = |anchor| {
        doc.set_style(tip, &beside(anchor)).unwrap();
        doc.compute_layout(10, 4).unwrap();
        has_layout(&doc, tip) && has_layout(&doc, label)
    };

    assert!(place_against(lines[0]));

    let detached = doc.create_box();
    assert!(!place_against(detached));

    let elsewhere = Document::new();
    elsewhere.compute_layout(10, 4).unwrap();
    assert!(!place_against(elsewhere.root()));

    let mut hidden = Style::new();
    hidden.display(Display::None);
    doc.set_style(lines[1], &hidden).unwrap();
    assert!(!place_against(lines[1]));

    doc.remove_node(lines[2]).unwrap();
    assert!(!place_against(lines[2]));

    // Opacity changes reach no layout pass, so they cannot hide the node either.
    let mut transparent = Style::new();
    transparent.opacity(0.0);
    doc.set_style(lines[3], &transparent).unwrap();
    assert!(place_against(lines[3]));
}

#[test]
fn anchors_in_a_cycle_are_left_out() {
    let (doc, _, lines) = scrolling_column();
    let a = doc.create_box();
    let b = doc.create_box();
    doc.append_child(doc.root(), a).unwrap();
    doc.append_child(doc.root(), b).unwrap();
    doc.set_style(a, &beside(b)).unwrap();
    doc.set_style(b, &beside(a)).unwrap();

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let child = add_text(&doc, parent, "child", &Style::new());
    doc.set_style(parent, &below(child)).unwrap();

    let unrelated = add_text(&doc, doc.root(), "tip", &beside(lines[0]));
    doc.compute_layout(10, 4).unwrap();

    for node in [a, b, parent, child] {
        assert!(!has_layout(&doc, node), "{node:?}");
    }
    assert!(has_layout(&doc, unrelated));
}

#[test]
fn a_node_anchored_into_another_anchored_subtree_follows_it() {
    let (doc, _, lines) = scrolling_column();
    // Earlier in the tree than what it depends on, so placement cannot go in tree order.
    let under = doc.create_text("v");
    doc.append_child(doc.root(), under).unwrap();

    let tip = doc.create_box();
    doc.set_style(tip, &beside(lines[1])).unwrap();
    doc.append_child(doc.root(), tip).unwrap();
    let label = add_text(&doc, tip, "tip", &Style::new());
    doc.set_style(under, &below(label)).unwrap();
    doc.compute_layout(10, 4).unwrap();

    let label_rect = rect_of(&doc, label);
    assert_eq!((label_rect.x, label_rect.y), (5, 1));
    let under_rect = rect_of(&doc, under);
    assert_eq!((under_rect.x, under_rect.y), (5, 2));
}

#[test]
fn an_anchored_node_is_placed_with_the_offset_a_relayout_clamps_to() {
    let (doc, container, lines) = scrolling_column();
    let tip = add_text(&doc, doc.root(), "tip", &beside(lines[7]));
    doc.compute_layout(10, 4).unwrap();
    doc.scroll_to(container, 0, 4).unwrap();
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(rect_of(&doc, tip).y, 3);

    // Six rows left: the offset clamps from 4 to 2, and line7 draws on row 3.
    for line in &lines[..2] {
        doc.remove_node(*line).unwrap();
    }
    doc.compute_layout(10, 4).unwrap();
    assert_eq!(doc.scroll_offset(container).y, 2);
    assert_eq!(rect_of(&doc, tip).y, 3);
}

#[test]
fn a_scroll_reruns_layout_only_while_an_anchored_node_exists() {
    let (doc, container, lines) = scrolling_column();
    let needs_layout = || lock::mutex(&doc.inner.layout).needs_compute(10, 4);

    doc.scroll_to(container, 0, 1).unwrap();
    assert!(!needs_layout());

    let tip = add_text(&doc, doc.root(), "tip", &beside(lines[3]));
    doc.compute_layout(10, 4).unwrap();
    doc.scroll_to(container, 0, 2).unwrap();
    assert!(needs_layout());

    doc.remove_node(tip).unwrap();
    doc.compute_layout(10, 4).unwrap();
    doc.scroll_to(container, 0, 3).unwrap();
    assert!(!needs_layout());
}

// -- Style resolution tests ---------------------------------------

#[test]
fn set_style_gets_resolved() {
    let doc = Document::new();
    let node = doc.create_box();

    let mut style = Style::new();
    style.width(Length::Cells(42));
    style.padding(EdgeInsets::symmetric(2, 1));
    style.margin(EdgeInsets::new(1, 2, 3, 4));
    style.flex_direction(FlexDirection::Column);
    style.flex_basis(Length::Cells(3));
    style.flex_grow(1.0);
    style.flex_shrink(0.5);
    style.flex_wrap(FlexWrap::Wrap);
    style.gap(FlexGap::new(1, 2));
    style.align_self(AlignSelf::Center);
    style.align_content(AlignContent::Center);
    doc.set_style(node, &style).unwrap();

    let resolved = doc.resolved_style(node).unwrap();
    assert_eq!(resolved.width, Length::Cells(42));
    assert_eq!(resolved.padding, EdgeInsets::symmetric(2, 1));
    assert_eq!(resolved.margin, EdgeInsets::new(1, 2, 3, 4));
    assert_eq!(resolved.flex_direction, FlexDirection::Column);
    assert_eq!(resolved.flex_basis, Length::Cells(3));
    assert_eq!(resolved.flex_grow, 1.0);
    assert_eq!(resolved.flex_shrink, 0.5);
    assert_eq!(resolved.flex_wrap, FlexWrap::Wrap);
    assert_eq!(resolved.gap, FlexGap::new(1, 2));
    assert_eq!(resolved.align_self, Some(AlignSelf::Center));
    assert_eq!(resolved.align_content, AlignContent::Center);
    assert_eq!(resolved.opacity, 1.0); // Inherit → default
    assert_eq!(resolved.color, ResolvedColor::white()); // Inherit → default
}

#[test]
fn set_style_missing_node_returns_error() {
    let doc = Document::new();
    let missing = NodeId::new(999);

    assert_eq!(
        doc.set_style(missing, &Style::new()),
        Err(TuidomError::NodeNotFound { id: missing })
    );
}

#[test]
fn set_transition_missing_node_returns_error() {
    let doc = Document::new();
    let missing = NodeId::new(999);
    let config = TransitionConfig::new(
        TransitionProperty::Opacity,
        Duration::from_millis(100),
        Easing::Linear,
    );

    assert_eq!(
        doc.set_transition(missing, config),
        Err(TuidomError::NodeNotFound { id: missing })
    );
}

#[test]
fn remove_transition_is_ok_without_one_and_needs_the_node() {
    let doc = Document::new();
    let node = doc.create_box();
    let missing = NodeId::new(999);

    assert_eq!(
        doc.remove_transition(node, TransitionProperty::Opacity),
        Ok(())
    );
    assert_eq!(
        doc.remove_transition(missing, TransitionProperty::Opacity),
        Err(TuidomError::NodeNotFound { id: missing })
    );
}

#[test]
fn update_style_invalidates_cache() {
    let doc = Document::new();
    let node = doc.create_box();

    let mut style = Style::new();
    style.width(Length::Cells(10));
    doc.set_style(node, &style).unwrap();

    assert_eq!(doc.resolved_style(node).unwrap().width, Length::Cells(10));

    doc.update_style(node, |s| {
        s.width(Length::Cells(20));
    })
    .unwrap();

    assert_eq!(doc.resolved_style(node).unwrap().width, Length::Cells(20));
}

#[test]
fn panicking_update_style_does_not_partially_mutate_style() {
    let doc = Document::new();
    let node = doc.create_box();

    let mut style = Style::new();
    style.width(Length::Cells(10));
    doc.set_style(node, &style).unwrap();
    assert_eq!(doc.resolved_style(node).unwrap().width, Length::Cells(10));

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = doc.update_style(node, |style| {
            style.width(Length::Cells(20));
            panic!("boom");
        });
    }));

    assert!(result.is_err());
    assert_eq!(doc.resolved_style(node).unwrap().width, Length::Cells(10));
}

#[test]
fn update_style_missing_node_returns_error() {
    let doc = Document::new();
    let missing = NodeId::new(999);

    assert_eq!(
        doc.update_style(missing, |s| s.opacity(0.5)),
        Err(TuidomError::NodeNotFound { id: missing })
    );
}

#[test]
fn resolved_style_missing_node_returns_error() {
    let doc = Document::new();
    let missing = NodeId::new(999);

    assert!(matches!(
        doc.resolved_style(missing),
        Err(TuidomError::NodeNotFound { id }) if id == missing
    ));
}

#[test]
fn unset_properties_use_defaults_not_parent_values() {
    let doc = Document::new();

    let parent = doc.create_box();
    let mut parent_style = Style::new();
    parent_style.color(Color::red());
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_text("hi");
    doc.append_child(parent, child).unwrap();

    let child_resolved = doc.resolved_style(child).unwrap();
    assert_eq!(child_resolved.color, ResolvedColor::white());
    assert_eq!(child_resolved.width, Length::Auto);
    assert_eq!(child_resolved.padding, EdgeInsets::ZERO);
    assert_eq!(child_resolved.margin, EdgeInsets::ZERO);
    assert_eq!(child_resolved.flex_direction, FlexDirection::Row);
    assert_eq!(child_resolved.flex_basis, Length::Auto);
    assert_eq!(child_resolved.flex_grow, 0.0);
    assert_eq!(child_resolved.flex_shrink, 1.0);
    assert_eq!(child_resolved.flex_wrap, FlexWrap::NoWrap);
    assert_eq!(child_resolved.gap, FlexGap::ZERO);
    assert_eq!(child_resolved.align_self, None);
    assert_eq!(child_resolved.align_content, AlignContent::Stretch);
}

#[test]
fn explicitly_inherits_from_parent() {
    let doc = Document::new();

    let parent = doc.create_box();
    let mut parent_style = Style::new();
    parent_style.color(Color::red());
    parent_style.padding(EdgeInsets::all(2));
    parent_style.margin(EdgeInsets::new(1, 2, 3, 4));
    parent_style.flex_direction(FlexDirection::Column);
    parent_style.flex_basis(Length::Cells(3));
    parent_style.flex_grow(1.0);
    parent_style.flex_shrink(0.5);
    parent_style.flex_wrap(FlexWrap::Wrap);
    parent_style.gap(FlexGap::new(1, 2));
    parent_style.align_self(AlignSelf::Center);
    parent_style.align_content(AlignContent::Center);
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_text("hi");
    let mut child_style = Style::new();
    child_style.inherit_color();
    child_style.inherit_padding();
    child_style.inherit_margin();
    child_style.inherit_flex_direction();
    child_style.inherit_flex_basis();
    child_style.inherit_flex_grow();
    child_style.inherit_flex_shrink();
    child_style.inherit_flex_wrap();
    child_style.inherit_gap();
    child_style.inherit_align_self();
    child_style.inherit_align_content();
    doc.set_style(child, &child_style).unwrap();
    doc.append_child(parent, child).unwrap();

    let child_resolved = doc.resolved_style(child).unwrap();
    assert_eq!(child_resolved.color, ResolvedColor::red());
    assert_eq!(child_resolved.padding, EdgeInsets::all(2));
    assert_eq!(child_resolved.margin, EdgeInsets::new(1, 2, 3, 4));
    assert_eq!(child_resolved.flex_direction, FlexDirection::Column);
    assert_eq!(child_resolved.flex_basis, Length::Cells(3));
    assert_eq!(child_resolved.flex_grow, 1.0);
    assert_eq!(child_resolved.flex_shrink, 0.5);
    assert_eq!(child_resolved.flex_wrap, FlexWrap::Wrap);
    assert_eq!(child_resolved.gap, FlexGap::new(1, 2));
    assert_eq!(child_resolved.align_self, Some(AlignSelf::Center));
    assert_eq!(child_resolved.align_content, AlignContent::Center);
    assert_eq!(child_resolved.width, Length::Auto);
}

#[test]
fn override_breaks_inheritance() {
    let doc = Document::new();

    let parent = doc.create_box();
    let mut parent_style = Style::new();
    parent_style.color(Color::red());
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_text("hi");
    let mut child_style = Style::new();
    child_style.color(Color::blue()); // Explicit override
    doc.set_style(child, &child_style).unwrap();
    doc.append_child(parent, child).unwrap();

    let child_resolved = doc.resolved_style(child).unwrap();
    assert_eq!(child_resolved.color, ResolvedColor::blue()); // Override wins
}

#[test]
fn insert_before_triggers_re_resolve() {
    let doc = Document::new();

    let parent_red = doc.create_box();
    let mut red_style = Style::new();
    red_style.color(Color::red());
    doc.set_style(parent_red, &red_style).unwrap();

    let parent_blue = doc.create_box();
    let mut blue_style = Style::new();
    blue_style.color(Color::blue());
    doc.set_style(parent_blue, &blue_style).unwrap();

    let child = doc.create_text("movable");
    let mut child_style = Style::new();
    child_style.inherit_color();
    doc.set_style(child, &child_style).unwrap();
    doc.append_child(parent_red, child).unwrap();

    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::red()
    );

    // Move to blue parent
    let anchor = doc.create_box();
    doc.append_child(parent_blue, anchor).unwrap();
    doc.insert_before(parent_blue, child, anchor).unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::blue()
    );
}

fn stacking_context_box(doc: &Document) -> NodeId {
    let node = doc.create_box();
    let mut style = Style::new();
    style.stacking_context(true);
    doc.set_style(node, &style).unwrap();
    node
}

fn focusable_child(doc: &Document, parent: NodeId) -> NodeId {
    let node = doc.create_box();
    doc.append_child(parent, node).unwrap();
    doc.set_focusable(node, true).unwrap();
    node
}

#[test]
fn focus_context_defaults_to_the_document_root() {
    let doc = Document::new();
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focus_context_depth(), 1);
}

#[test]
fn push_focus_context_requires_a_stacking_context() {
    let doc = Document::new();
    let panel = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();

    assert_eq!(
        doc.push_focus_context(panel),
        Err(TuidomError::NotAStackingContext { id: panel })
    );
    assert_eq!(doc.active_focus_context(), doc.root());
}

#[test]
fn push_focus_context_rejects_an_already_open_context() {
    let doc = Document::new();
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();

    doc.push_focus_context(modal).unwrap();
    assert_eq!(
        doc.push_focus_context(modal),
        Err(TuidomError::FocusContextAlreadyOpen { id: modal })
    );
    assert_eq!(doc.focus_context_depth(), 2);
}

#[test]
fn push_focus_context_focuses_the_first_focusable_inside_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let confirm = focusable_child(&doc, modal);
    let cancel = focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();

    assert_eq!(doc.active_focus_context(), modal);
    assert_eq!(doc.focused(), Some(confirm));
    assert_ne!(doc.focused(), Some(cancel));
}

#[test]
fn focus_first_focuses_the_first_enabled_node_in_the_active_context() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    doc.focus(background).unwrap();

    // Opened while empty, the context has nothing to focus.
    doc.push_focus_context(modal).unwrap();
    assert_eq!(doc.focused(), None);
    assert_eq!(doc.focus_first(), Ok(None));

    let skipped = focusable_child(&doc, modal);
    doc.set_disabled(skipped, true).unwrap();
    let first = focusable_child(&doc, modal);
    focusable_child(&doc, modal);
    assert_eq!(doc.focus_first(), Ok(Some(first)));
    assert_eq!(doc.focused(), Some(first));
}

#[test]
fn push_focus_context_dispatches_blur_then_focus_across_the_boundary() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let confirm = focusable_child(&doc, modal);

    doc.focus(background).unwrap();

    let calls = Arc::new(Mutex::new(Vec::new()));
    let blur_calls = calls.clone();
    doc.on_blur(background, move |_| {
        blur_calls.lock().unwrap().push("blur background");
    })
    .unwrap();
    let focus_calls = calls.clone();
    doc.on_focus(confirm, move |_| {
        focus_calls.lock().unwrap().push("focus confirm");
    })
    .unwrap();

    doc.push_focus_context(modal).unwrap();

    assert_eq!(
        *calls.lock().unwrap(),
        vec!["blur background", "focus confirm"]
    );
}

#[test]
fn pop_focus_context_restores_the_interrupted_focus() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();

    assert_eq!(doc.pop_focus_context(), Ok(modal));
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn pop_focus_context_on_the_root_context_errors() {
    let doc = Document::new();
    assert_eq!(
        doc.pop_focus_context(),
        Err(TuidomError::CannotPopRootFocusContext)
    );
}

#[test]
fn nested_focus_contexts_unwind_in_order() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());

    let outer = stacking_context_box(&doc);
    doc.append_child(doc.root(), outer).unwrap();
    let outer_button = focusable_child(&doc, outer);

    // A nested modal is a sibling of the first, not a descendant.
    let inner = stacking_context_box(&doc);
    doc.append_child(doc.root(), inner).unwrap();
    let inner_button = focusable_child(&doc, inner);

    doc.focus(background).unwrap();
    doc.push_focus_context(outer).unwrap();
    assert_eq!(doc.focused(), Some(outer_button));

    doc.push_focus_context(inner).unwrap();
    assert_eq!(doc.focused(), Some(inner_button));
    assert_eq!(doc.focus_context_depth(), 3);

    doc.pop_focus_context().unwrap();
    assert_eq!(doc.active_focus_context(), outer);
    assert_eq!(doc.focused(), Some(outer_button));

    doc.pop_focus_context().unwrap();
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn pop_focus_context_clears_focus_when_the_remembered_node_is_gone() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.remove_node(background).unwrap();

    doc.pop_focus_context().unwrap();

    assert_eq!(doc.focused(), None);
}

#[test]
fn pop_focus_context_clears_focus_when_the_remembered_node_is_disabled() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.set_disabled(background, true).unwrap();

    doc.pop_focus_context().unwrap();

    assert_eq!(doc.focused(), None);
}

#[test]
fn removing_an_open_focus_context_node_closes_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();

    doc.remove_node(modal).unwrap();

    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn removing_a_focus_context_under_another_closes_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let lower = stacking_context_box(&doc);
    let upper = stacking_context_box(&doc);
    doc.append_child(doc.root(), lower).unwrap();
    doc.append_child(doc.root(), upper).unwrap();
    doc.push_focus_context(lower).unwrap();
    doc.push_focus_context(upper).unwrap();

    doc.remove_node(lower).unwrap();
    assert_eq!(doc.focus_context_depth(), 2);

    doc.pop_focus_context().unwrap();
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.is_inert(background), Ok(false));
}

#[test]
fn tab_order_is_scoped_to_the_active_focus_context() {
    let doc = Document::new();
    // Background focusables sit on both sides of the modal in DOM order, so an unscoped
    // walk would escape the context in one direction or the other.
    focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let confirm = focusable_child(&doc, modal);
    let cancel = focusable_child(&doc, modal);
    focusable_child(&doc, doc.root());

    doc.push_focus_context(modal).unwrap();
    assert_eq!(doc.focused(), Some(confirm));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(cancel));

    // Tab does not wrap, and stops at the context edge instead of falling through.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(cancel));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(confirm));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::BackTab));
    assert_eq!(doc.focused(), Some(confirm));
}

/// Set a node's `display`, keeping it a stacking context so it stays valid as a focus context.
fn set_display(doc: &Document, node: NodeId, display: Display) {
    let mut style = Style::new();
    style.stacking_context(true);
    style.display(display);
    doc.set_style(node, &style).unwrap();
}

#[test]
fn hiding_a_focus_context_releases_its_trap_until_it_is_shown() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);
    let cancel = focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.focus(cancel).unwrap();

    set_display(&doc, modal, Display::None);
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
    assert!(!doc.is_inert(background).unwrap());
    assert_eq!(doc.focus_context_depth(), 2);

    set_display(&doc, modal, Display::Flex);
    assert_eq!(doc.active_focus_context(), modal);
    assert_eq!(doc.focused(), Some(cancel));
    assert!(doc.is_inert(background).unwrap());
}

#[test]
fn hiding_an_ancestor_of_a_focus_context_releases_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let screen = doc.create_box();
    doc.append_child(doc.root(), screen).unwrap();
    let modal = stacking_context_box(&doc);
    doc.append_child(screen, modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();

    let mut hidden = Style::new();
    hidden.display(Display::None);
    doc.set_style(screen, &hidden).unwrap();
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn moving_a_focus_context_under_a_hidden_node_releases_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let shelf = doc.create_box();
    doc.append_child(doc.root(), shelf).unwrap();
    let mut hidden = Style::new();
    hidden.display(Display::None);
    doc.set_style(shelf, &hidden).unwrap();
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();

    doc.append_child(shelf, modal).unwrap();
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn tab_follows_the_innermost_context_that_is_not_hidden() {
    let doc = Document::new();
    focusable_child(&doc, doc.root());
    let outer = stacking_context_box(&doc);
    doc.append_child(doc.root(), outer).unwrap();
    let first = focusable_child(&doc, outer);
    let second = focusable_child(&doc, outer);
    let inner = stacking_context_box(&doc);
    doc.append_child(outer, inner).unwrap();
    let nested = focusable_child(&doc, inner);

    doc.push_focus_context(outer).unwrap();
    doc.push_focus_context(inner).unwrap();
    assert_eq!(doc.focused(), Some(nested));

    set_display(&doc, inner, Display::None);
    assert_eq!(doc.active_focus_context(), outer);
    assert_eq!(doc.focused(), Some(first));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(second));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(second));

    set_display(&doc, inner, Display::Flex);
    assert_eq!(doc.focused(), Some(nested));
}

#[test]
fn popping_a_hidden_innermost_context_closes_it() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    set_display(&doc, modal, Display::None);

    assert_eq!(doc.pop_focus_context(), Ok(modal));
    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(doc.focused(), Some(background));

    set_display(&doc, modal, Display::Flex);
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn a_context_pushed_on_a_hidden_node_takes_effect_when_shown() {
    let doc = Document::new();
    let background = focusable_child(&doc, doc.root());
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let confirm = focusable_child(&doc, modal);
    set_display(&doc, modal, Display::None);

    doc.focus(background).unwrap();
    doc.push_focus_context(modal).unwrap();
    assert_eq!(doc.focus_context_depth(), 2);
    assert_eq!(doc.active_focus_context(), doc.root());
    assert_eq!(doc.focused(), Some(background));

    set_display(&doc, modal, Display::Flex);
    assert_eq!(doc.active_focus_context(), modal);
    assert_eq!(doc.focused(), Some(confirm));

    assert_eq!(doc.pop_focus_context(), Ok(modal));
    assert_eq!(doc.focused(), Some(background));
}

#[test]
fn a_context_resolves_with_a_pseudo_style_on_it_or_above_it() {
    for styled in ["context", "parent", "root"] {
        let doc = Document::new();
        let parent = doc.create_box();
        doc.append_child(doc.root(), parent).unwrap();
        let modal = stacking_context_box(&doc);
        doc.append_child(parent, modal).unwrap();
        let node = match styled {
            "context" => modal,
            "parent" => parent,
            _ => doc.root(),
        };
        doc.set_disabled_style(node, &Style::new()).unwrap();
        doc.push_focus_context(modal).unwrap();

        // Restyling the root leaves no resolved style cached.
        doc.update_style(doc.root(), |style| style.bold(true))
            .unwrap();

        assert!(doc.resolved_style(modal).is_ok(), "{styled}");
        assert_eq!(doc.active_focus_context(), modal, "{styled}");
    }
}

#[test]
fn a_focused_context_node_takes_its_focus_style() {
    let doc = Document::new();
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    doc.set_focusable(modal, true).unwrap();
    let mut focused = Style::new();
    focused.italic(true);
    doc.set_focus_style(modal, &focused).unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.focus(modal).unwrap();

    doc.update_style(doc.root(), |style| style.bold(true))
        .unwrap();

    assert!(doc.resolved_style(modal).unwrap().italic);
}

#[test]
fn a_context_hidden_by_any_declared_display_traps_nothing() {
    for hidden_by in ["itself", "an ancestor", "inheriting", "its disabled style"] {
        let doc = Document::new();
        let parent = doc.create_box();
        doc.append_child(doc.root(), parent).unwrap();
        let modal = stacking_context_box(&doc);
        doc.append_child(parent, modal).unwrap();
        let mut none = Style::new();
        none.display(Display::None);
        doc.push_focus_context(modal).unwrap();
        assert_eq!(doc.active_focus_context(), modal, "{hidden_by}");

        match hidden_by {
            "itself" => set_display(&doc, modal, Display::None),
            "an ancestor" => set_display(&doc, parent, Display::None),
            "inheriting" => {
                set_display(&doc, parent, Display::None);
                doc.update_style(modal, |style| style.display = StyleValue::Inherit)
                    .unwrap();
            }
            _ => {
                doc.set_disabled_style(modal, &none).unwrap();
                assert_eq!(doc.active_focus_context(), modal);
                doc.set_disabled(modal, true).unwrap();
            }
        }

        assert_eq!(doc.active_focus_context(), doc.root(), "{hidden_by}");
    }
}

/// A background button at (0,0) and a modal at (2,0) holding one button, side by side so a
/// click can target either without overlap.
fn modal_scene(doc: &Document) -> (NodeId, NodeId, NodeId) {
    let mut background_style = Style::new();
    background_style.position(Position::Absolute { x: 0, y: 0 });
    background_style.width(Length::Cells(2));
    background_style.height(Length::Cells(1));

    let background = doc.create_box();
    doc.append_child(doc.root(), background).unwrap();
    doc.set_style(background, &background_style).unwrap();
    doc.set_focusable(background, true).unwrap();

    let mut modal_style = Style::new();
    modal_style.stacking_context(true);
    modal_style.position(Position::Absolute { x: 2, y: 0 });
    modal_style.width(Length::Cells(2));
    modal_style.height(Length::Cells(1));

    let modal = doc.create_box();
    doc.append_child(doc.root(), modal).unwrap();
    doc.set_style(modal, &modal_style).unwrap();

    let mut confirm_style = Style::new();
    confirm_style.width(Length::Cells(2));
    confirm_style.height(Length::Cells(1));

    let confirm = doc.create_box();
    doc.append_child(modal, confirm).unwrap();
    doc.set_style(confirm, &confirm_style).unwrap();
    doc.set_focusable(confirm, true).unwrap();

    (background, modal, confirm)
}

#[test]
fn is_inert_reports_nodes_outside_the_active_focus_context() {
    let doc = Document::new();
    let (background, modal, confirm) = modal_scene(&doc);

    // Nothing is inert while the root context is active.
    assert_eq!(doc.is_inert(background), Ok(false));
    assert_eq!(doc.is_inert(confirm), Ok(false));

    doc.push_focus_context(modal).unwrap();

    assert_eq!(doc.is_inert(background), Ok(true));
    assert_eq!(doc.is_inert(doc.root()), Ok(true));
    assert_eq!(doc.is_inert(modal), Ok(false));
    assert_eq!(doc.is_inert(confirm), Ok(false));

    doc.pop_focus_context().unwrap();
    assert_eq!(doc.is_inert(background), Ok(false));
}

#[test]
fn inert_nodes_cannot_be_focused() {
    let doc = Document::new();
    let (background, modal, confirm) = modal_scene(&doc);

    doc.push_focus_context(modal).unwrap();

    assert_eq!(
        doc.focus(background),
        Err(TuidomError::NodeNotFocusable { id: background })
    );
    assert_eq!(doc.focused(), Some(confirm));
}

#[test]
fn inert_nodes_swallow_input_events() {
    let doc = Document::new();
    let (background, modal, confirm) = modal_scene(&doc);

    let background_clicks = Arc::new(AtomicUsize::new(0));
    let confirm_clicks = Arc::new(AtomicUsize::new(0));
    {
        let background_clicks = background_clicks.clone();
        doc.on_click(background, move |_| {
            background_clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let confirm_clicks = confirm_clicks.clone();
        doc.on_click(confirm, move |_| {
            confirm_clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    runtime.simulate_click(0, 0);
    assert_eq!(background_clicks.load(Ordering::SeqCst), 1);

    doc.push_focus_context(modal).unwrap();

    // The background is inert now: its click is dropped, not bubbled to the root.
    runtime.simulate_click(0, 0);
    assert_eq!(background_clicks.load(Ordering::SeqCst), 1);

    // The modal still works.
    runtime.simulate_click(2, 0);
    assert_eq!(confirm_clicks.load(Ordering::SeqCst), 1);
}

#[test]
fn events_inside_a_focus_context_still_bubble_to_the_root() {
    let doc = Document::new();
    let (_, modal, confirm) = modal_scene(&doc);

    let root_clicks = Arc::new(AtomicUsize::new(0));
    {
        let root_clicks = root_clicks.clone();
        doc.on_click(doc.root(), move |_| {
            root_clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    doc.push_focus_context(modal).unwrap();
    runtime.simulate_click(2, 0);

    // The root is inert, but bubbling from a live target is not interaction *with* the root.
    assert_eq!(root_clicks.load(Ordering::SeqCst), 1);
    assert_eq!(doc.focused(), Some(confirm));
}

#[test]
fn inert_nodes_are_not_focused_by_hover_and_cannot_be_pressed() {
    let doc = Document::new();
    let (background, modal, confirm) = modal_scene(&doc);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    doc.push_focus_context(modal).unwrap();

    runtime.simulate_mouse_move(0, 0);
    assert_eq!(doc.focused(), Some(confirm));

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    assert_eq!(doc.active(), None);
    runtime.simulate_mouse_up(0, 0, MouseButton::Left);

    assert_eq!(doc.set_active(background, true), Ok(()));
    assert_eq!(doc.active(), None);
}

#[test]
fn making_a_disabled_or_inert_node_active_leaves_the_active_node() {
    let doc = Document::new();
    let (background, modal, confirm) = modal_scene(&doc);
    let disabled = doc.create_box();
    doc.append_child(modal, disabled).unwrap();
    doc.set_disabled(disabled, true).unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.set_active(confirm, true).unwrap();

    for blocked in [background, disabled] {
        assert_eq!(doc.set_active(blocked, true), Ok(()));
        assert_eq!(doc.active(), Some(confirm));
    }
}

#[test]
fn spatial_navigation_skips_inert_candidates_instead_of_dead_ending_on_them() {
    let doc = Document::new();

    fn absolute_button(doc: &Document, parent: NodeId, x: i32, width: u16) -> NodeId {
        let mut style = Style::new();
        style.position(Position::Absolute { x, y: 0 });
        style.width(Length::Cells(width));
        style.height(Length::Cells(1));

        let node = doc.create_box();
        doc.append_child(parent, node).unwrap();
        doc.set_style(node, &style).unwrap();
        doc.set_focusable(node, true).unwrap();
        node
    }

    let mut modal_style = Style::new();
    modal_style.stacking_context(true);
    modal_style.position(Position::Absolute { x: 0, y: 0 });
    modal_style.width(Length::Cells(8));
    modal_style.height(Length::Cells(1));

    let modal = doc.create_box();
    doc.append_child(doc.root(), modal).unwrap();
    doc.set_style(modal, &modal_style).unwrap();

    let far = absolute_button(&doc, modal, 0, 2);
    let current = absolute_button(&doc, modal, 6, 2);

    // A background button sits *between* the two modal buttons on screen, so it is the
    // nearest candidate to the left even though it is outside the context.
    let between = absolute_button(&doc, doc.root(), 3, 2);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 8, 2);
    runtime.render().unwrap();

    doc.push_focus_context(modal).unwrap();
    doc.focus(current).unwrap();

    // Skipping the inert candidate lets the search reach the valid one behind it; without
    // the skip, the nearest match would be `between` and the arrow key would do nothing.
    runtime.simulate_key(KeyCode::Left);
    assert_eq!(doc.focused(), Some(far));
    assert_ne!(doc.focused(), Some(between));
}

#[test]
fn inert_nodes_do_not_merge_the_disabled_style() {
    let doc = Document::new();
    let (background, modal, _) = modal_scene(&doc);

    let mut disabled_style = Style::new();
    disabled_style.color(Color::red());
    doc.set_disabled_style(background, &disabled_style).unwrap();

    let before = doc.resolved_style(background).unwrap().color;
    doc.push_focus_context(modal).unwrap();

    // Inertness blocks interaction without restyling: content behind a modal keeps its
    // own appearance rather than looking disabled.
    assert!(doc.is_inert(background).unwrap());
    assert_eq!(doc.resolved_style(background).unwrap().color, before);
    assert_ne!(
        doc.resolved_style(background).unwrap().color,
        ResolvedColor::red()
    );
}

/// Records the position and target of every press outside `context`.
fn record_presses_outside(doc: &Document, context: NodeId) -> Arc<Mutex<Vec<(i32, i32, NodeId)>>> {
    let presses = Arc::new(Mutex::new(Vec::new()));
    let seen = presses.clone();
    doc.on_press_outside(context, move |event| {
        seen.lock()
            .unwrap()
            .push((event.x, event.y, event.target()));
    })
    .unwrap();
    presses
}

#[test]
fn a_press_outside_the_focus_context_is_reported_on_the_context() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);
    let presses = record_presses_outside(&doc, modal);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    // Nothing is trapped yet, so the press is an ordinary one.
    runtime.simulate_click(0, 0);
    assert!(presses.lock().unwrap().is_empty());

    doc.push_focus_context(modal).unwrap();
    runtime.simulate_click(2, 0);
    assert!(presses.lock().unwrap().is_empty());

    // On an inert node, and on empty space, which targets the inert root.
    runtime.simulate_click(0, 0);
    runtime.simulate_click(1, 1);
    assert_eq!(*presses.lock().unwrap(), vec![(0, 0, modal), (1, 1, modal)]);
}

/// Counts the mouse downs, mouse ups and clicks `node` receives.
fn count_pointer_events(doc: &Document, node: NodeId) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    doc.on_mouse_down(node, move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let seen = count.clone();
    doc.on_mouse_up(node, move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let seen = count.clone();
    doc.on_click(node, move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    count
}

#[test]
fn a_press_outside_is_consumed_even_once_the_context_closes() {
    let doc = Document::new();
    let (background, modal, _) = modal_scene(&doc);
    let background_events = count_pointer_events(&doc, background);
    let d = doc.clone();
    doc.on_press_outside(modal, move |_| {
        d.pop_focus_context().unwrap();
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    // The background is live again once the handler returns, but the press and its release
    // belong to the dismissal, so the background sees no mouse down, mouse up, or click.
    runtime.simulate_click(0, 0);
    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(background_events.load(Ordering::SeqCst), 0);

    runtime.simulate_click(0, 0);
    assert_eq!(background_events.load(Ordering::SeqCst), 3);
}

#[test]
fn a_passed_through_press_reaches_its_target_once_the_context_closes() {
    let doc = Document::new();
    let (background, modal, _) = modal_scene(&doc);
    let background_events = count_pointer_events(&doc, background);
    let d = doc.clone();
    doc.on_press_outside(modal, move |event| {
        d.pop_focus_context().unwrap();
        event.pass_through();
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    runtime.simulate_click(0, 0);
    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(background_events.load(Ordering::SeqCst), 3);
}

#[test]
fn a_passed_through_press_is_consumed_while_the_context_stays_open() {
    let doc = Document::new();
    let (background, modal, _) = modal_scene(&doc);
    let background_events = count_pointer_events(&doc, background);
    doc.on_press_outside(modal, |event| event.pass_through())
        .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    runtime.simulate_click(0, 0);
    assert_eq!(doc.focus_context_depth(), 2);
    assert_eq!(background_events.load(Ordering::SeqCst), 0);
}

#[test]
fn a_press_outside_carries_its_button_through() {
    let doc = Document::new();
    let (background, modal, _) = modal_scene(&doc);
    let outside = Arc::new(Mutex::new(Vec::new()));
    let seen = outside.clone();
    let d = doc.clone();
    doc.on_press_outside(modal, move |event| {
        seen.lock().unwrap().push(event.button);
        // Only a right press goes on, as a context menu passes them.
        if event.button == MouseButton::Right {
            d.pop_focus_context().unwrap();
            event.pass_through();
        }
    })
    .unwrap();
    let downs = Arc::new(Mutex::new(Vec::new()));
    let seen = downs.clone();
    doc.on_mouse_down(background, move |event| {
        seen.lock().unwrap().push(event.button);
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    runtime.simulate_click(0, 0);
    runtime.simulate_mouse_down(0, 0, MouseButton::Right);
    runtime.simulate_mouse_up(0, 0, MouseButton::Right);
    assert_eq!(
        *outside.lock().unwrap(),
        vec![MouseButton::Left, MouseButton::Right]
    );
    assert_eq!(*downs.lock().unwrap(), vec![MouseButton::Right]);
}

#[test]
fn a_press_outside_starts_no_selection_drag() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);
    let text = doc.create_text("abcd");
    doc.append_child(doc.root(), text).unwrap();
    let mut below = Style::new();
    below.position(Position::Absolute { x: 0, y: 1 });
    doc.set_style(text, &below).unwrap();

    let d = doc.clone();
    doc.on_press_outside(modal, move |_| {
        d.pop_focus_context().unwrap();
    })
    .unwrap();

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    // The text is selectable again once the handler closes the context, but the drag began
    // as the dismissing press.
    runtime.simulate_mouse_drag((0, 1), (3, 1));
    assert_eq!(doc.focus_context_depth(), 1);
    assert_eq!(doc.selection(), None);
}

#[test]
fn only_the_innermost_focus_context_hears_a_press_outside() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);

    let mut dropdown_style = Style::new();
    dropdown_style.stacking_context(true);
    dropdown_style.position(Position::Absolute { x: 0, y: 1 });
    dropdown_style.width(Length::Cells(2));
    dropdown_style.height(Length::Cells(1));
    let dropdown = doc.create_box();
    doc.append_child(doc.root(), dropdown).unwrap();
    doc.set_style(dropdown, &dropdown_style).unwrap();

    let modal_presses = record_presses_outside(&doc, modal);
    let dropdown_presses = record_presses_outside(&doc, dropdown);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.push_focus_context(dropdown).unwrap();

    // A press inside the outer context is still outside the inner one.
    runtime.simulate_click(2, 0);
    runtime.simulate_click(0, 0);
    assert_eq!(dropdown_presses.lock().unwrap().len(), 2);
    assert!(modal_presses.lock().unwrap().is_empty());
}

/// Records the position and target of every hover outside `context`.
fn record_hovers_outside(doc: &Document, context: NodeId) -> Arc<Mutex<Vec<(i32, i32, NodeId)>>> {
    let hovers = Arc::new(Mutex::new(Vec::new()));
    let seen = hovers.clone();
    doc.on_hover_outside(context, move |event| {
        seen.lock()
            .unwrap()
            .push((event.x, event.y, event.target()));
    })
    .unwrap();
    hovers
}

#[test]
fn a_hover_outside_the_focus_context_is_reported_on_the_context() {
    let doc = Document::new();
    let (_, modal, confirm) = modal_scene(&doc);
    let hovers = record_hovers_outside(&doc, modal);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();

    // Nothing is trapped yet, so the move only focuses what it lands on.
    runtime.simulate_mouse_move(0, 0);
    assert!(hovers.lock().unwrap().is_empty());

    doc.push_focus_context(modal).unwrap();
    doc.blur();
    runtime.simulate_mouse_move(2, 0);
    assert!(hovers.lock().unwrap().is_empty());
    assert_eq!(doc.focused(), Some(confirm));

    // On an inert node, and on empty space, which targets the inert root. Every move counts,
    // not only the first one out.
    runtime.simulate_mouse_move(0, 0);
    runtime.simulate_mouse_move(1, 0);
    runtime.simulate_mouse_move(1, 1);
    assert_eq!(
        *hovers.lock().unwrap(),
        vec![(0, 0, modal), (1, 0, modal), (1, 1, modal)]
    );
    assert_eq!(doc.focused(), Some(confirm));
}

#[test]
fn a_held_move_outside_the_focus_context_is_no_hover() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);
    let hovers = record_hovers_outside(&doc, modal);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();

    runtime.simulate_mouse_down(2, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(0, 0, MouseButton::Left);
    runtime.simulate_mouse_up(0, 0, MouseButton::Left);
    assert!(hovers.lock().unwrap().is_empty());
}

#[test]
fn only_the_innermost_focus_context_hears_a_hover_outside() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);

    let mut dropdown_style = Style::new();
    dropdown_style.stacking_context(true);
    dropdown_style.position(Position::Absolute { x: 0, y: 1 });
    dropdown_style.width(Length::Cells(2));
    dropdown_style.height(Length::Cells(1));
    let dropdown = doc.create_box();
    doc.append_child(doc.root(), dropdown).unwrap();
    doc.set_style(dropdown, &dropdown_style).unwrap();

    let modal_hovers = record_hovers_outside(&doc, modal);
    let dropdown_hovers = record_hovers_outside(&doc, dropdown);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 4, 2);
    runtime.render().unwrap();
    doc.push_focus_context(modal).unwrap();
    doc.push_focus_context(dropdown).unwrap();

    // A move inside the outer context is still outside the inner one.
    runtime.simulate_mouse_move(2, 0);
    runtime.simulate_mouse_move(0, 0);
    assert_eq!(dropdown_hovers.lock().unwrap().len(), 2);
    assert!(modal_hovers.lock().unwrap().is_empty());
}

#[test]
fn key_dispatch_targets_the_active_focus_context_when_nothing_is_focused() {
    let doc = Document::new();
    let (_, modal, _) = modal_scene(&doc);

    let modal_keys = Arc::new(AtomicUsize::new(0));
    {
        let modal_keys = modal_keys.clone();
        doc.on_key_press(modal, move |_| {
            modal_keys.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }

    doc.push_focus_context(modal).unwrap();
    doc.blur();
    assert_eq!(doc.focused(), None);

    // Dispatching from the root instead would start bubbling outside the modal, so the
    // modal's own handler would never run.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));
    assert_eq!(modal_keys.load(Ordering::SeqCst), 1);
}

#[test]
fn escape_blurs_first_then_reaches_the_focus_context_handler() {
    let doc = Document::new();
    let (_, modal, confirm) = modal_scene(&doc);

    let closes = Arc::new(AtomicUsize::new(0));
    {
        let closes = closes.clone();
        let doc_for_handler = doc.clone();
        doc.on_key_press(modal, move |event| {
            // The documented modal idiom: Escape closes only once focus is already cleared.
            if event.code == KeyCode::Esc && doc_for_handler.focused().is_none() {
                closes.fetch_add(1, Ordering::SeqCst);
            }
        })
        .unwrap();
    }

    doc.push_focus_context(modal).unwrap();
    assert_eq!(doc.focused(), Some(confirm));

    // First press blurs the focused node inside the context.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Esc));
    assert_eq!(doc.focused(), None);
    assert_eq!(closes.load(Ordering::SeqCst), 0);

    // Second press reaches the modal itself.
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Esc));
    assert_eq!(closes.load(Ordering::SeqCst), 1);
}

#[test]
fn tab_order_skips_hidden_subtrees() {
    let doc = Document::new();
    let visible = focusable_child(&doc, doc.root());

    let hidden = doc.create_box();
    doc.append_child(doc.root(), hidden).unwrap();
    let mut hidden_style = Style::new();
    hidden_style.display(Display::None);
    doc.set_style(hidden, &hidden_style).unwrap();

    // Focusable, but inside a hidden subtree — and hidden itself is not focusable, so this
    // also covers pruning rather than merely skipping the hidden node.
    let offscreen = focusable_child(&doc, hidden);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(visible));

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(visible));
    assert_ne!(doc.focused(), Some(offscreen));

    // Showing the subtree puts it back in the tab order.
    doc.update_style(hidden, |style| style.display(Display::Flex))
        .unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Tab));
    assert_eq!(doc.focused(), Some(offscreen));
}

// ---------------------------------------------------------------------------
// Color variables
// ---------------------------------------------------------------------------

#[test]
fn a_document_color_variable_resolves_on_any_node() {
    let doc = Document::new();
    doc.set_color_var("--primary", Color::red());

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.background(Color::var("--primary"));
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::red())
    );
}

#[test]
fn a_color_variable_is_in_scope_for_descendants() {
    let doc = Document::new();

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut parent_style = Style::new();
    parent_style.color_var("--accent", Color::blue());
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_box();
    doc.append_child(parent, child).unwrap();
    let mut child_style = Style::new();
    child_style.background(Color::var("--accent"));
    doc.set_style(child, &child_style).unwrap();

    assert_eq!(
        doc.resolved_style(child).unwrap().background,
        Some(ResolvedColor::blue())
    );
}

#[test]
fn a_node_variable_shadows_the_document_variable() {
    let doc = Document::new();
    doc.set_color_var("--accent", Color::red());

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color_var("--accent", Color::blue());
    style.background(Color::var("--accent"));
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::blue())
    );
}

#[test]
fn a_variable_declaration_can_derive_from_the_name_it_shadows() {
    // The declaration resolves against the parent's scope, so shadowing a name with a derivation
    // of itself terminates instead of looping.
    let doc = Document::new();
    doc.set_color_var("--accent", Color::oklch(0.5, 0.1, 180.0));

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color_var("--accent", Color::var("--accent").darken(0.25));
    style.background(Color::var("--accent"));
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::oklch(0.25, 0.1, 180.0))
    );
}

#[test]
fn an_undefined_variable_falls_back_to_the_property_default() {
    let doc = Document::new();

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color(Color::var("--nope"));
    style.background(Color::var("--nope").darken(0.1));
    doc.set_style(node, &style).unwrap();

    let resolved = doc.resolved_style(node).unwrap();
    assert_eq!(resolved.color, ResolvedColor::white());
    assert_eq!(resolved.background, None);
}

#[test]
fn a_broken_variable_declaration_leaves_the_name_undefined_rather_than_inherited() {
    // Falling through to the ancestor's value would paint the ancestor's color and hide the
    // broken declaration entirely.
    let doc = Document::new();
    doc.set_color_var("--accent", Color::red());

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color_var("--accent", Color::var("--typo"));
    style.background(Color::var("--accent"));
    doc.set_style(node, &style).unwrap();

    assert_eq!(doc.resolved_style(node).unwrap().background, None);
}

#[test]
fn changing_a_document_variable_re_resolves_the_tree() {
    let doc = Document::new();
    doc.set_color_var("--primary", Color::red());

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.background(Color::var("--primary"));
    doc.set_style(node, &style).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::red())
    );

    doc.set_color_var("--primary", Color::blue());
    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::blue())
    );

    doc.remove_color_var("--primary");
    assert_eq!(doc.resolved_style(node).unwrap().background, None);
}

#[test]
fn changing_a_node_variable_re_resolves_its_subtree() {
    let doc = Document::new();

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut parent_style = Style::new();
    parent_style.color_var("--accent", Color::red());
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_box();
    doc.append_child(parent, child).unwrap();
    let mut child_style = Style::new();
    child_style.background(Color::var("--accent"));
    doc.set_style(child, &child_style).unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().background,
        Some(ResolvedColor::red())
    );

    doc.update_style(parent, |s| s.color_var("--accent", Color::blue()))
        .unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().background,
        Some(ResolvedColor::blue())
    );
}

#[test]
fn a_pseudo_state_style_can_reference_a_variable() {
    let doc = Document::new();
    doc.set_color_var("--accent", Color::blue());

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();

    let mut focus_style = Style::new();
    focus_style.background(Color::var("--accent"));
    doc.set_focus_style(node, &focus_style).unwrap();

    assert_eq!(doc.resolved_style(node).unwrap().background, None);

    doc.focus(node).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::blue())
    );
}

// ---------------------------------------------------------------------------
// current_bg() / current_fg()
// ---------------------------------------------------------------------------

#[test]
fn current_fg_resolves_to_the_nodes_own_color() {
    let doc = Document::new();

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color(Color::red());
    style.border_color(Color::current_fg());
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().border_color,
        Some(ResolvedColor::red())
    );
}

#[test]
fn current_bg_in_color_resolves_to_the_nodes_own_background() {
    // A foreground derived from the background it sits on is the point of the feature, so `color`
    // sees this node's background rather than the parent's.
    let doc = Document::new();

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.background(Color::oklch(0.5, 0.1, 180.0));
    style.color(Color::current_bg().lighten(0.25));
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::oklch(0.75, 0.1, 180.0)
    );
}

#[test]
fn current_bg_in_background_resolves_to_the_parents_background() {
    // Self-reference is circular, so in `background` itself the reference means the background the
    // node would otherwise have sat on.
    let doc = Document::new();

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut parent_style = Style::new();
    parent_style.background(Color::oklch(0.5, 0.1, 180.0));
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_box();
    doc.append_child(parent, child).unwrap();
    let mut child_style = Style::new();
    child_style.background(Color::current_bg().lighten(0.25));
    doc.set_style(child, &child_style).unwrap();

    assert_eq!(
        doc.resolved_style(child).unwrap().background,
        Some(ResolvedColor::oklch(0.75, 0.1, 180.0))
    );
}

#[test]
fn current_bg_sees_through_transparent_ancestors() {
    let doc = Document::new();

    let painted = doc.create_box();
    doc.append_child(doc.root(), painted).unwrap();
    let mut painted_style = Style::new();
    painted_style.background(Color::oklch(0.5, 0.1, 180.0));
    doc.set_style(painted, &painted_style).unwrap();

    // No background of its own — it shows the painted ancestor.
    let transparent = doc.create_box();
    doc.append_child(painted, transparent).unwrap();

    let child = doc.create_box();
    doc.append_child(transparent, child).unwrap();
    let mut child_style = Style::new();
    child_style.color(Color::current_bg().lighten(0.25));
    doc.set_style(child, &child_style).unwrap();

    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::oklch(0.75, 0.1, 180.0)
    );
}

#[test]
fn a_contrast_color_follows_the_background_it_sits_on() {
    let doc = Document::new();

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut light = Style::new();
    light.background(Color::oklch(0.9, 0.0, 0.0));
    doc.set_style(parent, &light).unwrap();

    let child = doc.create_box();
    doc.append_child(parent, child).unwrap();
    let mut child_style = Style::new();
    child_style.color(Color::current_bg().contrast());
    doc.set_style(child, &child_style).unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::black()
    );

    doc.update_style(parent, |s| s.background(Color::oklch(0.2, 0.0, 0.0)))
        .unwrap();
    assert_eq!(
        doc.resolved_style(child).unwrap().color,
        ResolvedColor::white()
    );
}

#[test]
fn current_bg_falls_back_to_the_declared_terminal_background() {
    let doc = Document::new();
    doc.set_terminal_background(Color::oklch(0.25, 0.05, 250.0));

    // Nothing in this node's ancestry paints a background.
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color(Color::current_bg());
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::oklch(0.25, 0.05, 250.0)
    );
}

#[test]
fn changing_the_terminal_background_re_resolves_the_tree() {
    let doc = Document::new();

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color(Color::current_bg());
    doc.set_style(node, &style).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::black()
    );

    doc.set_terminal_background(Color::red());
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::red()
    );
}

#[test]
fn a_color_variable_can_derive_from_the_terminal_background() {
    let doc = Document::new();
    doc.set_terminal_background(Color::oklch(0.25, 0.05, 250.0));
    doc.set_color_var("--surface", Color::current_bg().lighten(0.25));

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.background(Color::var("--surface"));
    doc.set_style(node, &style).unwrap();

    assert_eq!(
        doc.resolved_style(node).unwrap().background,
        Some(ResolvedColor::oklch(0.5, 0.05, 250.0))
    );
}

#[test]
fn resolve_color_reads_the_nodes_variable_scope() {
    let doc = Document::new();
    doc.set_color_var("--primary", Color::red());
    doc.set_color_var("--accent", Color::red());

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut parent_style = Style::new();
    parent_style.color_var("--accent", Color::green());
    doc.set_style(parent, &parent_style).unwrap();

    let child = doc.create_box();
    doc.append_child(parent, child).unwrap();
    let mut child_style = Style::new();
    child_style.color_var("--accent", Color::blue());
    doc.set_style(child, &child_style).unwrap();

    let accent = Color::var("--accent");
    assert_eq!(
        doc.resolve_color(parent, &accent).unwrap(),
        Some(ResolvedColor::green())
    );
    assert_eq!(
        doc.resolve_color(child, &accent).unwrap(),
        Some(ResolvedColor::blue())
    );
    assert_eq!(
        doc.resolve_color(child, &Color::var("--primary")).unwrap(),
        Some(ResolvedColor::red())
    );
}

#[test]
fn resolve_color_takes_current_bg_and_fg_from_the_node() {
    let doc = Document::new();
    doc.set_terminal_background(Color::oklch(0.2, 0.0, 0.0));

    let parent = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    let mut parent_style = Style::new();
    parent_style.background(Color::oklch(0.4, 0.1, 200.0));
    doc.set_style(parent, &parent_style).unwrap();

    let plain = doc.create_box();
    doc.append_child(parent, plain).unwrap();
    let painted = doc.create_box();
    doc.append_child(parent, painted).unwrap();
    let mut painted_style = Style::new();
    painted_style.background(Color::oklch(0.6, 0.1, 30.0));
    painted_style.color(Color::blue());
    doc.set_style(painted, &painted_style).unwrap();

    assert_eq!(
        doc.resolve_color(plain, &Color::current_bg()).unwrap(),
        Some(ResolvedColor::oklch(0.4, 0.1, 200.0))
    );
    assert_eq!(
        doc.resolve_color(painted, &Color::current_bg()).unwrap(),
        Some(ResolvedColor::oklch(0.6, 0.1, 30.0))
    );
    assert_eq!(
        doc.resolve_color(painted, &Color::current_fg()).unwrap(),
        Some(ResolvedColor::blue())
    );
    assert_eq!(
        doc.resolve_color(doc.root(), &Color::current_bg()).unwrap(),
        Some(ResolvedColor::oklch(0.2, 0.0, 0.0))
    );
}

#[test]
fn resolve_color_applies_derivations() {
    let doc = Document::new();
    doc.set_color_var("--accent", Color::oklch(0.5, 0.1, 180.0));
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    assert_eq!(
        doc.resolve_color(node, &Color::var("--accent").darken(0.25))
            .unwrap(),
        Some(ResolvedColor::oklch(0.25, 0.1, 180.0))
    );
}

#[test]
fn resolve_color_is_none_for_a_variable_out_of_scope() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();

    assert_eq!(
        doc.resolve_color(node, &Color::var("--nope").darken(0.1))
            .unwrap(),
        None
    );
}

#[test]
fn resolve_color_on_a_missing_node_is_an_error() {
    let doc = Document::new();
    let missing = NodeId::new(999);

    assert_eq!(
        doc.resolve_color(missing, &Color::red()).unwrap_err(),
        TuidomError::NodeNotFound { id: missing }
    );
}

#[test]
fn an_unset_color_takes_the_document_default() {
    let doc = Document::new();
    let plain = doc.create_text("plain");
    doc.append_child(doc.root(), plain).unwrap();
    let styled = doc.create_text("styled");
    doc.append_child(doc.root(), styled).unwrap();
    let mut style = Style::new();
    style.color(Color::blue());
    doc.set_style(styled, &style).unwrap();
    assert_eq!(
        doc.resolved_style(plain).unwrap().color,
        ResolvedColor::white()
    );

    doc.set_default_color(Color::red());
    assert_eq!(
        doc.resolved_style(plain).unwrap().color,
        ResolvedColor::red()
    );
    assert_eq!(
        doc.resolved_style(styled).unwrap().color,
        ResolvedColor::blue()
    );
}

#[test]
fn the_default_color_resolves_in_each_node_scope() {
    let doc = Document::new();
    doc.set_color_var("--foreground", Color::red());
    doc.set_default_color(Color::var("--foreground"));

    let outside = doc.create_text("outside");
    doc.append_child(doc.root(), outside).unwrap();
    let scope = doc.create_box();
    doc.append_child(doc.root(), scope).unwrap();
    let mut scope_style = Style::new();
    scope_style.color_var("--foreground", Color::blue());
    doc.set_style(scope, &scope_style).unwrap();
    let inside = doc.create_text("inside");
    doc.append_child(scope, inside).unwrap();

    assert_eq!(
        doc.resolved_style(outside).unwrap().color,
        ResolvedColor::red()
    );
    assert_eq!(
        doc.resolved_style(inside).unwrap().color,
        ResolvedColor::blue()
    );
}

#[test]
fn an_unresolvable_color_falls_back_through_the_default() {
    let doc = Document::new();
    let node = doc.create_text("x");
    doc.append_child(doc.root(), node).unwrap();
    let mut style = Style::new();
    style.color(Color::var("--missing"));
    doc.set_style(node, &style).unwrap();

    doc.set_default_color(Color::red());
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::red()
    );

    doc.set_default_color(Color::var("--missing"));
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::white()
    );
}

#[test]
fn the_default_color_reaches_the_screen() {
    let doc = Document::new();
    doc.set_default_color(Color::red());
    let text = doc.create_text("x");
    doc.append_child(doc.root(), text).unwrap();

    let mut runtime = HeadlessRuntime::new(doc, 4, 1);
    runtime.render().unwrap();
    assert_eq!(
        runtime.cell(0, 0).unwrap().fg,
        Some(ScreenColor::from_rgb(255, 0, 0))
    );
}

#[test]
fn a_pseudo_style_background_is_what_its_other_colors_derive_from() {
    // A focus style that changes the background must have its own `current_bg()` colors resolve
    // against that new background, not the one it replaced.
    let doc = Document::new();

    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();
    let mut base = Style::new();
    base.background(Color::black());
    doc.set_style(node, &base).unwrap();

    let mut focus_style = Style::new();
    focus_style.background(Color::oklch(0.5, 0.1, 180.0));
    focus_style.color(Color::current_bg().lighten(0.25));
    doc.set_focus_style(node, &focus_style).unwrap();

    doc.focus(node).unwrap();
    assert_eq!(
        doc.resolved_style(node).unwrap().color,
        ResolvedColor::oklch(0.75, 0.1, 180.0)
    );
}

#[test]
fn effective_background_is_reported_on_the_resolved_style() {
    let doc = Document::new();
    doc.set_terminal_background(Color::blue());

    let painted = doc.create_box();
    doc.append_child(doc.root(), painted).unwrap();
    let mut painted_style = Style::new();
    painted_style.background(Color::red());
    doc.set_style(painted, &painted_style).unwrap();

    let child = doc.create_box();
    doc.append_child(painted, child).unwrap();

    let bare = doc.create_box();
    doc.append_child(doc.root(), bare).unwrap();

    assert_eq!(
        doc.resolved_style(painted).unwrap().effective_background,
        ResolvedColor::red()
    );
    assert_eq!(
        doc.resolved_style(child).unwrap().effective_background,
        ResolvedColor::red()
    );
    assert_eq!(
        doc.resolved_style(bare).unwrap().effective_background,
        ResolvedColor::blue()
    );
}

// -- Scrollbar drag -----------------------------------------------------------

/// A 10×4 screen with a 5-cell-wide scroll column holding 8 rows of content: the
/// vertical bar sits in column 4 with a 2-cell thumb over a 4-cell strip, so thumb
/// starts 0/1/2 map to offsets 0/2/4.
fn scrollbar_drag_setup() -> (Document, HeadlessRuntime, NodeId) {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(container, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();
    (doc, runtime, container)
}

#[test]
fn scrollbar_thumb_drag_scrolls_the_container() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();

    // Grabbing the thumb in place does not perturb the offset.
    runtime.simulate_mouse_down(4, 0, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 0);

    runtime.simulate_mouse_drag_move(4, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 2);

    // Dragging past the strip end clamps to the maximum offset.
    runtime.simulate_mouse_drag_move(4, 3, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 4);

    runtime.simulate_mouse_drag_move(4, 0, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 0);

    runtime.simulate_mouse_up(4, 0, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn scrollbar_track_press_jumps_the_thumb_and_keeps_dragging() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();

    // A press on the track's far end jumps the thumb under the cursor.
    runtime.simulate_mouse_down(4, 3, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 4);

    // The same press continues as a drag, grabbed where the thumb landed.
    runtime.simulate_mouse_drag_move(4, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 0);
}

#[test]
fn scrollbar_press_starts_no_selection_and_fires_no_click() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_for_handler = clicks.clone();
    doc.on_click(container, move |_| {
        clicks_for_handler.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    runtime.simulate_mouse_down(4, 0, MouseButton::Left);
    // Dragging across the text content selects nothing — the drag belongs to the bar.
    runtime.simulate_mouse_drag_move(1, 2, MouseButton::Left);
    assert_eq!(doc.selected_text(), None);
    runtime.simulate_mouse_up(4, 0, MouseButton::Left);

    // Down and up on the same strip cell still produces no click.
    assert_eq!(clicks.load(Ordering::Relaxed), 0);
}

#[test]
fn scrollbar_drag_does_not_move_focus() {
    let (doc, mut runtime, _container) = scrollbar_drag_setup();
    let other = doc.create_box();
    let mut style = Style::new();
    style.width(Length::Cells(2));
    style.height(Length::Cells(2));
    doc.set_style(other, &style).unwrap();
    doc.append_child(doc.root(), other).unwrap();
    doc.set_focusable(other, true).unwrap();
    runtime.render().unwrap();

    runtime.simulate_mouse_down(4, 0, MouseButton::Left);
    // The drag crosses a focusable node; hover-to-focus must not fire mid-drag.
    runtime.simulate_mouse_drag_move(6, 1, MouseButton::Left);
    assert_ne!(doc.focused(), Some(other));
}

#[test]
fn prevent_default_keeps_a_scrollbar_press_ordinary() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();
    doc.on_mouse_down(container, |event| event.prevent_default())
        .unwrap();
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_for_handler = clicks.clone();
    doc.on_click(container, move |_| {
        clicks_for_handler.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    runtime.simulate_mouse_down(4, 3, MouseButton::Left);
    runtime.simulate_mouse_drag_move(4, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 0);

    // With the grab suppressed the press behaves like any container press,
    // click candidacy included.
    runtime.simulate_mouse_up(4, 3, MouseButton::Left);
    assert_eq!(clicks.load(Ordering::Relaxed), 1);
}

#[test]
fn horizontal_scrollbar_drag_scrolls_x() {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.width(Length::Cells(5));
    style.overflow_x(Overflow::Scroll);
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for content in ["abcde", "fghij"] {
        let text = doc.create_text(content);
        doc.append_child(container, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    // A 3-cell thumb on a 5-cell strip along the bottom row.
    runtime.simulate_mouse_down(0, 1, MouseButton::Left);
    runtime.simulate_mouse_drag_move(4, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).x, 5);

    runtime.simulate_mouse_drag_move(0, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).x, 0);
}

// -- WhenScrolling scrollbars -------------------------------------------------

/// The scrollbar-drag fixture with `WhenScrolling` bars and fast timings: fully
/// visible for 100ms after activity, fading over the next 100ms.
fn when_scrolling_setup() -> (Document, HeadlessRuntime, NodeId) {
    let doc = Document::new();
    let container = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.scrollbar_show(ScrollbarShow::WhenScrolling);
    style.scrollbar_hide_delay(Duration::from_millis(100));
    style.scrollbar_fade_duration(Duration::from_millis(100));
    doc.set_style(container, &style).unwrap();
    doc.append_child(doc.root(), container).unwrap();
    for i in 0..8 {
        let text = doc.create_text(format!("line{i}"));
        doc.append_child(container, text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();
    (doc, runtime, container)
}

/// The bar column's top cell: `░`/`█` while the bar shows, content otherwise.
fn bar_top_cell(runtime: &HeadlessRuntime) -> ScreenCell {
    runtime.cell(4, 0).unwrap()
}

#[test]
fn when_scrolling_bar_appears_on_scroll_and_fades_away() {
    let (doc, mut runtime, container) = when_scrolling_setup();

    // Never scrolled: no bar, the content shows through.
    assert_eq!(bar_top_cell(&runtime).text, "0");

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");
    let opaque_fg = bar_top_cell(&runtime).fg;

    // Still opaque just before the hide delay elapses.
    runtime.advance_time(Duration::from_millis(90));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");
    assert_eq!(bar_top_cell(&runtime).fg, opaque_fg);

    // Mid-fade the glyph is still there but its color has faded toward the background.
    runtime.advance_time(Duration::from_millis(60));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");
    assert_ne!(bar_top_cell(&runtime).fg, opaque_fg);

    // Past delay + fade the bar is gone and the scrolled content shows again.
    runtime.advance_time(Duration::from_millis(60));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "1");
}

#[test]
fn renewed_scrolling_restarts_the_hide_countdown() {
    let (doc, mut runtime, container) = when_scrolling_setup();

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.advance_time(Duration::from_millis(150));
    doc.scroll_to(container, 0, 2).unwrap();

    // The second scroll landed mid-fade; the bar is opaque and held again.
    runtime.advance_time(Duration::from_millis(90));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");
}

#[test]
fn grabbed_when_scrolling_bar_stays_visible() {
    let (doc, mut runtime, container) = when_scrolling_setup();

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();

    // Offset 1 puts the 2-cell thumb on rows 1-2; grab it there.
    runtime.simulate_mouse_down(4, 1, MouseButton::Left);
    runtime.advance_time(Duration::from_secs(5));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");

    // Release restarts the countdown rather than hiding instantly.
    runtime.simulate_mouse_up(4, 1, MouseButton::Left);
    runtime.advance_time(Duration::from_millis(90));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "░");

    runtime.advance_time(Duration::from_millis(200));
    runtime.render().unwrap();
    assert_eq!(bar_top_cell(&runtime).text, "1");
}

#[test]
fn scrollbar_fade_schedule_tracks_phases_and_prunes() {
    let (doc, mut runtime, container) = when_scrolling_setup();

    // Nothing scrolled yet: nothing scheduled, nothing recorded.
    assert!(!doc.scrollbar_fade_schedule(doc.now()).is_active());

    // Fully visible: one deadline wake at fade start, no smooth ticking.
    doc.scroll_to(container, 0, 1).unwrap();
    let schedule = doc.scrollbar_fade_schedule(doc.now());
    assert!(!schedule.fading);
    assert_eq!(
        schedule.next_deadline,
        Some(doc.now() + Duration::from_millis(100))
    );

    // Mid-fade: smooth ticking, no further deadline.
    runtime.advance_time(Duration::from_millis(150));
    let schedule = doc.scrollbar_fade_schedule(doc.now());
    assert!(schedule.fading);
    assert_eq!(schedule.next_deadline, None);

    // Fully faded: inactive, and the activity entry is pruned.
    runtime.advance_time(Duration::from_millis(100));
    assert!(!doc.scrollbar_fade_schedule(doc.now()).is_active());
    assert!(lock::mutex(&doc.inner.scroll_activity).is_empty());
}

#[test]
fn always_shown_scrollbars_schedule_nothing() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();

    doc.scroll_to(container, 0, 2).unwrap();
    runtime.render().unwrap();

    // An `Always` bar records no activity and asks for no frames.
    assert!(lock::mutex(&doc.inner.scroll_activity).is_empty());
    assert!(!doc.scrollbar_fade_schedule(doc.now()).is_active());
}

#[test]
fn grabbed_bar_schedules_nothing_until_release() {
    let (doc, mut runtime, container) = when_scrolling_setup();

    doc.scroll_to(container, 0, 1).unwrap();
    runtime.render().unwrap();
    runtime.simulate_mouse_down(4, 1, MouseButton::Left);

    // Pinned visible while held: no deadline, no ticking, however stale the activity.
    runtime.advance_time(Duration::from_secs(5));
    assert!(!doc.scrollbar_fade_schedule(doc.now()).is_active());

    // Release restarts the countdown, so scheduling resumes.
    runtime.simulate_mouse_up(4, 1, MouseButton::Left);
    let schedule = doc.scrollbar_fade_schedule(doc.now());
    assert!(schedule.next_deadline.is_some());
}

/// The panic hook must not tear the terminal down for a handler panic that is
/// caught and survived, so every downstream callback runs guarded. Observing the
/// guard from inside a handler is what proves dispatch actually sets it.
#[test]
fn handlers_run_guarded_against_the_panic_hook() {
    let doc = Document::new();
    let guarded = Arc::new(Mutex::new(None));

    let observed = guarded.clone();
    doc.on_resize(move |_| {
        *observed.lock().unwrap() = Some(crate::panic::catching_panic());
    });

    assert!(
        !crate::panic::catching_panic(),
        "the dispatching thread starts unguarded"
    );
    doc.dispatch_resize(ResizeEvent {
        width: 80,
        height: 24,
    });

    assert_eq!(*guarded.lock().unwrap(), Some(true));
    assert!(
        !crate::panic::catching_panic(),
        "the guard must not outlive the dispatch"
    );
}

/// A targeted, bubbling handler gets the same guard as the document-level ones.
#[test]
fn targeted_handlers_run_guarded_and_survive_a_panic() {
    let doc = Document::new();
    let guarded = Arc::new(Mutex::new(None));
    let reached_parent = Arc::new(AtomicUsize::new(0));

    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();

    doc.on_click(child, |_| panic!("handler bug")).unwrap();

    let observed = guarded.clone();
    let parent_hits = reached_parent.clone();
    doc.on_click(doc.root(), move |_| {
        *observed.lock().unwrap() = Some(crate::panic::catching_panic());
        parent_hits.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    let mut click = MouseEvent::new(0, 0, MouseButton::Left);
    doc.dispatch_click_to(child, &mut click);

    assert_eq!(*guarded.lock().unwrap(), Some(true));
    assert_eq!(
        reached_parent.load(Ordering::Relaxed),
        1,
        "a panicking child handler must not stop the event bubbling"
    );
    assert!(!crate::panic::catching_panic());
}

/// A bell rides the next flush, so it is only ever heard if one is scheduled.
/// Nothing on screen has to change for that to be true.
#[tokio::test]
async fn bell_schedules_a_frame() {
    let doc = Document::new();

    let notified = doc.inner.notify.notified();
    doc.bell();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .expect("bell must wake the render task");
}

#[tokio::test]
async fn a_clipboard_write_schedules_a_frame() {
    let doc = Document::new();

    let notified = doc.inner.notify.notified();
    doc.copy_to_clipboard("text");
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .expect("a clipboard write must wake the render task");
}

#[test]
fn a_pending_bell_is_claimed_once() {
    let doc = Document::new();

    assert!(!doc.take_pending_bell(), "no bell has been rung yet");
    doc.bell();
    assert!(doc.take_pending_bell());
    assert!(
        !doc.take_pending_bell(),
        "the frame that claimed the bell consumed it"
    );
}

#[test]
fn window_focus_and_blur_reach_document_listeners() {
    let doc = Document::new();
    let log = Arc::new(Mutex::new(Vec::new()));

    let focus_log = log.clone();
    doc.on_window_focus(move |_| focus_log.lock().unwrap().push("focus"));
    let blur_log = log.clone();
    doc.on_window_blur(move |_| blur_log.lock().unwrap().push("blur"));

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.simulate_window_blur();
    runtime.simulate_window_focus();
    runtime.simulate_window_blur();

    assert_eq!(&*log.lock().unwrap(), &["blur", "focus", "blur"]);
}

/// Window focus is the OS window, not the DOM. Alt-tabbing away and back must
/// return the user to the node they left — including through a modal's trapped
/// focus context, which is where losing it would be most destructive.
#[test]
fn window_focus_changes_leave_dom_focus_untouched() {
    let doc = Document::new();

    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), modal).unwrap();
    let inner = focusable_child(&doc, modal);

    doc.push_focus_context(modal).unwrap();
    doc.focus(inner).unwrap();

    let focused_before = doc.focused();
    let depth_before = lock::mutex(&doc.inner.focus_contexts).depth();
    assert_eq!(focused_before, Some(inner));

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.simulate_window_blur();
    assert_eq!(
        doc.focused(),
        focused_before,
        "blur must not clear DOM focus"
    );

    runtime.simulate_window_focus();
    assert_eq!(doc.focused(), focused_before);
    assert_eq!(
        lock::mutex(&doc.inner.focus_contexts).depth(),
        depth_before,
        "the focus stack must survive a window focus cycle"
    );
}

#[test]
fn window_focus_is_stored_before_its_listeners_run() {
    let doc = Document::new();
    assert!(doc.window_focused(), "assumed focused until told otherwise");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let (on_focus, on_blur) = (seen.clone(), seen.clone());
    let (focus_doc, blur_doc) = (doc.clone(), doc.clone());
    doc.on_window_focus(move |_| on_focus.lock().unwrap().push(focus_doc.window_focused()));
    doc.on_window_blur(move |_| on_blur.lock().unwrap().push(blur_doc.window_focused()));

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.simulate_window_blur();
    assert!(!doc.window_focused());
    runtime.simulate_window_focus();
    assert!(doc.window_focused());
    assert_eq!(&*seen.lock().unwrap(), &[false, true]);
}

/// A document holding one input, nothing focused, its clock frozen.
fn blink_setup() -> (Document, HeadlessRuntime, NodeId) {
    let doc = Document::new();
    let input = doc.create_input("abc");
    doc.append_child(doc.root(), input).unwrap();
    let runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    (doc, runtime, input)
}

fn blink(doc: &Document) -> Option<(bool, Instant)> {
    doc.cursor_blink(doc.now())
        .map(|blink| (blink.on, blink.next))
}

#[test]
fn regaining_window_focus_blinks_the_cursor_for_five_seconds() {
    let (doc, mut runtime, input) = blink_setup();
    doc.focus(input).unwrap();
    runtime.advance_time(Duration::from_secs(5));
    assert_eq!(blink(&doc), None);

    runtime.simulate_window_blur();
    assert_eq!(blink(&doc), None);
    runtime.simulate_window_focus();
    let start = doc.now();
    let at = |ms: u64| start + Duration::from_millis(ms);

    assert_eq!(blink(&doc), Some((true, at(500))));
    runtime.advance_time(Duration::from_millis(499));
    assert_eq!(blink(&doc), Some((true, at(500))));
    runtime.advance_time(Duration::from_millis(1));
    assert_eq!(blink(&doc), Some((false, at(1000))));
    runtime.advance_time(Duration::from_millis(500));
    assert_eq!(blink(&doc), Some((true, at(1500))));
    runtime.advance_time(Duration::from_millis(3500));
    assert_eq!(blink(&doc), Some((false, at(5000))), "the last off phase");
    runtime.advance_time(Duration::from_millis(500));
    assert_eq!(blink(&doc), None, "over, and the cursor stays shown");
}

#[test]
fn losing_window_focus_ends_the_blink() {
    let (doc, mut runtime, input) = blink_setup();
    doc.focus(input).unwrap();
    runtime.advance_time(Duration::from_millis(700));
    runtime.simulate_window_blur();
    assert_eq!(blink(&doc), None);

    runtime.simulate_window_focus();
    let next = doc.now() + Duration::from_millis(500);
    assert_eq!(
        blink(&doc),
        Some((true, next)),
        "a new focus starts a new blink"
    );
}

#[test]
fn focusing_an_input_starts_a_blink_and_focusing_anything_else_ends_it() {
    let (doc, mut runtime, input) = blink_setup();
    let other = doc.create_input("def");
    doc.append_child(doc.root(), other).unwrap();
    let button = focusable_child(&doc, doc.root());
    assert_eq!(blink(&doc), None, "no blink on startup");

    doc.focus(button).unwrap();
    assert_eq!(blink(&doc), None);
    doc.focus(input).unwrap();
    assert_eq!(
        blink(&doc),
        Some((true, doc.now() + Duration::from_millis(500)))
    );

    runtime.advance_time(Duration::from_millis(700));
    doc.focus(other).unwrap();
    let next = doc.now() + Duration::from_millis(500);
    assert_eq!(blink(&doc), Some((true, next)), "each input starts its own");

    doc.focus(button).unwrap();
    assert_eq!(blink(&doc), None, "no cursor left to blink");
}

#[test]
fn only_a_focused_input_in_a_focused_window_blinks() {
    let (doc, mut runtime, input) = blink_setup();
    let button = focusable_child(&doc, doc.root());

    doc.focus(button).unwrap();
    runtime.simulate_window_blur();
    runtime.simulate_window_focus();
    assert_eq!(blink(&doc), None, "refocusing the window over a button");

    runtime.simulate_window_blur();
    doc.focus(input).unwrap();
    assert_eq!(
        blink(&doc),
        None,
        "focusing an input in an unfocused window"
    );
}

#[test]
fn removing_the_focused_input_ends_the_blink() {
    let (doc, _runtime, input) = blink_setup();
    doc.focus(input).unwrap();
    doc.remove_node(input).unwrap();
    assert_eq!(blink(&doc), None);
}

#[test]
fn a_key_the_focused_input_takes_ends_the_blink() {
    let (doc, mut runtime, input) = blink_setup();
    doc.focus(input).unwrap();

    runtime.simulate_key(KeyCode::Up);
    assert!(
        blink(&doc).is_some(),
        "a single-line input declines up, so the blink goes on"
    );
    runtime.simulate_key(KeyCode::Char('d'));
    assert_eq!(blink(&doc), None);
}

fn kitty_terminal() -> TerminalInfo {
    TerminalInfo {
        name: Some("kitty".to_string()),
        probed: true,
        ..TerminalInfo::default()
    }
}

#[test]
fn terminal_info_is_stored_before_its_listeners_run() {
    let doc = Document::new();
    assert_eq!(doc.terminal(), None);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let d = doc.clone();
    doc.on_terminal_info(move |event| {
        log.lock().unwrap().push((event.info.clone(), d.terminal()));
    });

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    assert_eq!(doc.terminal(), None, "headless never probes");
    runtime.set_terminal_info(kitty_terminal());

    assert_eq!(
        *seen.lock().unwrap(),
        [(kitty_terminal(), Some(kitty_terminal()))]
    );
    assert_eq!(doc.terminal(), Some(kitty_terminal()));
}

#[test]
fn terminal_info_listeners_can_be_removed() {
    let doc = Document::new();
    let calls = Arc::new(AtomicUsize::new(0));

    let hits = calls.clone();
    let handle = doc.on_terminal_info(move |_| {
        hits.fetch_add(1, Ordering::Relaxed);
    });

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.set_terminal_info(kitty_terminal());
    assert!(doc.remove_listener(handle));
    runtime.set_terminal_info(TerminalInfo::default());

    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(doc.terminal(), Some(TerminalInfo::default()));
}

#[test]
fn auto_draws_images_with_placeholders_only_where_the_terminal_supports_them() {
    let doc = Document::new();
    assert_eq!(doc.image_protocol(), ImageProtocol::Auto);
    assert_eq!(
        doc.image_drawing(),
        ImageDrawing::HalfBlock,
        "not probed yet"
    );

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.set_terminal_info(kitty_terminal());
    assert_eq!(doc.image_drawing(), ImageDrawing::HalfBlock);

    let mut placeholders = kitty_terminal();
    placeholders.graphics.placeholders = true;
    runtime.set_terminal_info(placeholders);
    assert_eq!(doc.image_drawing(), ImageDrawing::Placeholders);

    doc.set_image_protocol(ImageProtocol::HalfBlock);
    assert_eq!(doc.image_drawing(), ImageDrawing::HalfBlock);
}

#[tokio::test]
async fn terminal_info_that_changes_how_images_draw_or_measure_notifies_render() {
    let doc = Document::new();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.render().unwrap();

    let notified = doc.inner.notify.notified();
    runtime.set_terminal_info(kitty_terminal());
    assert!(
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .is_err()
    );

    let mut placeholders = kitty_terminal();
    placeholders.graphics.placeholders = true;
    let notified = doc.inner.notify.notified();
    runtime.set_terminal_info(placeholders.clone());
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    placeholders.pixel_size = with_cell_pixels(10, 20).pixel_size;
    let notified = doc.inner.notify.notified();
    runtime.set_terminal_info(placeholders);
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();
}

#[test]
fn the_kitty_protocol_draws_placeholders_whatever_the_terminal_says() {
    let doc = Document::new();
    doc.set_image_protocol(ImageProtocol::Kitty);
    assert_eq!(doc.image_drawing(), ImageDrawing::Placeholders);

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.set_terminal_info(TerminalInfo::default());
    assert_eq!(doc.image_drawing(), ImageDrawing::Placeholders);
}

#[test]
fn auto_prefers_placeholders_then_iterm2_then_sixel() {
    let doc = Document::new();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    let mut info = kitty_terminal();
    info.graphics.kitty = true;
    info.graphics.placeholders = true;
    info.graphics.iterm2 = true;
    info.graphics.sixel = true;
    runtime.set_terminal_info(info.clone());
    assert_eq!(doc.image_drawing(), ImageDrawing::Placeholders);

    info.graphics.placeholders = false;
    runtime.set_terminal_info(info.clone());
    assert_eq!(doc.image_drawing(), ImageDrawing::ITerm2);

    info.graphics.iterm2 = false;
    runtime.set_terminal_info(info.clone());
    assert_eq!(doc.image_drawing(), ImageDrawing::Sixel);

    info.graphics.sixel = false;
    runtime.set_terminal_info(info);
    assert_eq!(doc.image_drawing(), ImageDrawing::HalfBlock);
}

#[test]
fn auto_never_picks_iterm2_inside_a_multiplexer() {
    let doc = Document::new();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    let mut info = kitty_terminal();
    info.multiplexer = Some(Multiplexer {
        kind: MultiplexerKind::Tmux,
        version: None,
        passthrough: true,
    });
    info.graphics.iterm2 = true;
    runtime.set_terminal_info(info.clone());
    assert_eq!(doc.image_drawing(), ImageDrawing::HalfBlock);

    info.graphics.sixel = true;
    runtime.set_terminal_info(info);
    assert_eq!(doc.image_drawing(), ImageDrawing::Sixel);
}

#[test]
fn sixel_and_iterm2_are_drawn_whatever_the_terminal_says_when_forced() {
    let doc = Document::new();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.set_terminal_info(TerminalInfo::default());
    doc.set_image_protocol(ImageProtocol::Sixel);
    assert_eq!(doc.image_drawing(), ImageDrawing::Sixel);
    doc.set_image_protocol(ImageProtocol::ITerm2);
    assert_eq!(doc.image_drawing(), ImageDrawing::ITerm2);
}

#[tokio::test]
async fn changing_the_image_protocol_notifies_render() {
    let doc = Document::new();

    let notified = doc.inner.notify.notified();
    doc.set_image_protocol(ImageProtocol::HalfBlock);
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.set_image_protocol(ImageProtocol::HalfBlock);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .is_err()
    );
}

#[test]
fn window_focus_listeners_can_be_removed() {
    let doc = Document::new();
    let calls = Arc::new(AtomicUsize::new(0));

    let hits = calls.clone();
    let handle = doc.on_window_focus(move |_| {
        hits.fetch_add(1, Ordering::Relaxed);
    });

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 3);
    runtime.simulate_window_focus();
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    assert!(doc.remove_listener(handle));
    runtime.simulate_window_focus();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

/// Focused input in the tree, plus a sink recording every `on_input` value.
fn input_with_recorder(doc: &Document, content: &str) -> (NodeId, Arc<Mutex<Vec<String>>>) {
    let input = doc.create_input(content);
    doc.append_child(doc.root(), input).unwrap();
    doc.focus(input).unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    doc.on_input(input, move |event| {
        sink.lock().unwrap().push(event.value.clone());
    })
    .unwrap();

    (input, seen)
}

#[test]
fn typing_fires_input_with_the_new_value() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "");

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('h')));
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('i')));

    // The value carried is the value *after* the edit, which is the whole point: an
    // on_key_press handler reading input_value() sees the state before it.
    assert_eq!(&*seen.lock().unwrap(), &["h".to_string(), "hi".to_string()]);
    assert_eq!(doc.input_value(input).unwrap(), "hi");
}

#[test]
fn a_keystroke_that_edits_nothing_fires_no_input_event() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "ab");

    // Backspace at the very start and delete at the very end both no-op.
    doc.set_input_cursor(input, 0).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Backspace));
    doc.set_input_cursor(input, 2).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Delete));

    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(doc.input_value(input).unwrap(), "ab");
}

#[test]
fn cursor_movement_fires_no_input_event() {
    let doc = Document::new();
    let (_, seen) = input_with_recorder(&doc, "abc");

    for code in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Up,
        KeyCode::Down,
    ] {
        doc.dispatch_key_press(KeyEvent::new(code));
    }

    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn set_input_value_fires_no_input_event() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "");

    // Programmatic writes stay silent, so a downstream two-way binding pushing a value
    // into the input cannot loop back through its own listener.
    doc.set_input_value(input, "written").unwrap();

    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(doc.input_value(input).unwrap(), "written");
}

#[test]
fn enter_fires_only_in_a_multiline_input() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "a");

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(doc.input_value(input).unwrap(), "a");

    doc.set_input_multiline(input, true).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Enter));
    assert_eq!(&*seen.lock().unwrap(), &["a\n".to_string()]);
}

#[test]
fn backspace_over_a_selection_fires_once() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "abcd");

    doc.set_input_selection(input, 1..3).unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Backspace));

    assert_eq!(&*seen.lock().unwrap(), &["ad".to_string()]);
}

#[test]
fn input_events_bubble_to_an_ancestor() {
    let doc = Document::new();
    let form = doc.create_box();
    doc.append_child(doc.root(), form).unwrap();
    let input = doc.create_input("");
    doc.append_child(form, input).unwrap();
    doc.focus(input).unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    doc.on_input(form, move |event| {
        sink.lock()
            .unwrap()
            .push((event.target(), event.current_target(), event.phase()));
    })
    .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));

    // A form-shaped container observes the field without registering on it.
    assert_eq!(&*seen.lock().unwrap(), &[(input, form, EventPhase::Bubble)]);
}

#[test]
fn stop_propagation_keeps_an_input_event_off_the_ancestor() {
    let doc = Document::new();
    let form = doc.create_box();
    doc.append_child(doc.root(), form).unwrap();
    let input = doc.create_input("");
    doc.append_child(form, input).unwrap();
    doc.focus(input).unwrap();

    doc.on_input(input, |event| event.stop_propagation())
        .unwrap();
    let reached = Arc::new(AtomicUsize::new(0));
    let counter = reached.clone();
    doc.on_input(form, move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));

    assert_eq!(reached.load(Ordering::Relaxed), 0);
}

#[test]
fn preventing_the_key_default_suppresses_the_edit_and_the_event() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "");

    // The only place to intervene: the event itself reports a change already made, so it
    // carries no prevent_default of its own.
    doc.on_key_press(input, |event| event.prevent_default())
        .unwrap();
    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));

    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(doc.input_value(input).unwrap(), "");
}

#[test]
fn disabling_a_focused_input_blurs_it_so_later_keys_fire_nothing() {
    let doc = Document::new();
    let (input, seen) = input_with_recorder(&doc, "");

    doc.set_disabled(input, true).unwrap();
    assert_eq!(doc.focused(), None);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));

    // This is why on_input needs no disabled/inert exemption: the default action only
    // runs on the focused node, and a disabled node cannot hold focus.
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(doc.input_value(input).unwrap(), "");
}

// ---------------------------------------------------------------------------
// Hiding a focused node
// ---------------------------------------------------------------------------

#[test]
fn hiding_an_ancestor_blurs_the_focused_node_and_stops_its_keys() {
    let doc = Document::new();
    let panel = doc.create_box();
    let input = doc.create_input("");
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, input).unwrap();
    doc.focus(input).unwrap();

    doc.update_style(panel, |style| style.display(Display::None))
        .unwrap();

    // The input's own display is still Flex — hiding prunes the subtree at the ancestor,
    // which is why this cannot be answered by reading one style.
    assert_eq!(doc.focused(), None);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));
    assert_eq!(doc.input_value(input).unwrap(), "");
}

#[test]
fn hiding_the_focused_node_itself_blurs_it() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();
    doc.focus(node).unwrap();

    let keys = Arc::new(AtomicUsize::new(0));
    let sink = keys.clone();
    doc.on_key_press(node, move |_| {
        sink.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();

    doc.update_style(node, |style| style.display(Display::None))
        .unwrap();
    assert_eq!(doc.focused(), None);

    doc.dispatch_key_press(KeyEvent::new(KeyCode::Char('x')));
    assert_eq!(keys.load(Ordering::SeqCst), 0);
}

#[test]
fn hiding_the_focused_node_dispatches_blur() {
    let doc = Document::new();
    let node = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.set_focusable(node, true).unwrap();
    doc.focus(node).unwrap();

    let blurred = Arc::new(Mutex::new(Vec::new()));
    let sink = blurred.clone();
    doc.on_blur(node, move |event| {
        sink.lock().unwrap().push(event.target());
    })
    .unwrap();

    doc.update_style(node, |style| style.display(Display::None))
        .unwrap();

    // Focus does not just vanish: downstream that tracks it by event stays in sync.
    assert_eq!(&*blurred.lock().unwrap(), &[node]);
}

#[test]
fn hiding_an_unrelated_subtree_leaves_focus_alone() {
    let doc = Document::new();
    let node = doc.create_box();
    let other = doc.create_box();
    doc.append_child(doc.root(), node).unwrap();
    doc.append_child(doc.root(), other).unwrap();
    doc.set_focusable(node, true).unwrap();
    doc.focus(node).unwrap();

    doc.update_style(other, |style| style.display(Display::None))
        .unwrap();

    assert_eq!(doc.focused(), Some(node));
}

#[test]
fn a_node_under_a_hidden_ancestor_cannot_be_focused() {
    let doc = Document::new();
    let panel = doc.create_box();
    let node = doc.create_box();
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(panel, node).unwrap();
    doc.set_focusable(node, true).unwrap();

    doc.update_style(panel, |style| style.display(Display::None))
        .unwrap();

    assert_eq!(
        doc.focus(node),
        Err(TuidomError::NodeNotFocusable { id: node })
    );
    assert_eq!(doc.focused(), None);
}

#[test]
fn popping_a_context_does_not_restore_focus_to_a_node_hidden_meanwhile() {
    let doc = Document::new();
    let panel = doc.create_box();
    let outer = focusable_child(&doc, panel);
    let modal = stacking_context_box(&doc);
    doc.append_child(doc.root(), panel).unwrap();
    doc.append_child(doc.root(), modal).unwrap();
    focusable_child(&doc, modal);

    doc.focus(outer).unwrap();
    doc.push_focus_context(modal).unwrap();

    // Hiding what the outer context remembers, while it is not the active context.
    doc.update_style(panel, |style| style.display(Display::None))
        .unwrap();

    doc.pop_focus_context().unwrap();
    assert_eq!(doc.focused(), None);
}

// -- Keyboard selection extension ---------------------------------------------

/// Two stacked Text nodes on a 10×4 screen, so extension has both a within-node step
/// and a node boundary to cross.
fn selection_extension_setup() -> (Document, HeadlessRuntime) {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    doc.set_style(doc.root(), &column).unwrap();

    for content in ["abcd", "efgh"] {
        let text = doc.create_text(content);
        doc.append_child(doc.root(), text).unwrap();
    }

    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 4);
    runtime.render().unwrap();
    (doc, runtime)
}

/// Extend-only: with nothing selected there is no anchor to grow from, so the key is
/// declined outright rather than inventing a starting point.
#[test]
fn shift_arrows_do_nothing_without_an_existing_selection() {
    let (doc, mut runtime) = selection_extension_setup();
    assert_eq!(doc.selected_text(), None);

    runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
    runtime.simulate_key_with_modifiers(KeyCode::Down, KeyModifiers::SHIFT);

    assert_eq!(doc.selected_text(), None);
}

/// Horizontal extension steps by a grapheme and keeps going into the next Text node —
/// a selection is a range in the document, not in one node.
#[test]
fn shift_right_extends_by_a_grapheme_and_crosses_into_the_next_node() {
    let (doc, mut runtime) = selection_extension_setup();

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
    runtime.simulate_mouse_up(1, 0, MouseButton::Left);
    assert_eq!(doc.selected_text().as_deref(), Some("ab"));

    runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("abc"));

    runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
    runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("abcd"));

    // Off the end of the first node: the next step lands in the second one.
    runtime.simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("abcd\ne"));

    // And shrinks back the same way, since the anchor never moved.
    runtime.simulate_key_with_modifiers(KeyCode::Left, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("abcd"));
}

/// Vertical extension re-snaps through the same screen-cell mapping a drag uses, so it
/// lands on the column it started from.
#[test]
fn shift_down_extends_to_the_row_below() {
    let (doc, mut runtime) = selection_extension_setup();

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
    runtime.simulate_mouse_up(1, 0, MouseButton::Left);
    assert_eq!(doc.selected_text().as_deref(), Some("ab"));

    runtime.simulate_key_with_modifiers(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("abcd\nef"));

    runtime.simulate_key_with_modifiers(KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!(doc.selected_text().as_deref(), Some("ab"));
}

/// A plain arrow is still focus navigation, and a control chord is unbound here rather
/// than widened to its plain form.
#[test]
fn only_shifted_arrows_extend_a_selection() {
    let (doc, mut runtime) = selection_extension_setup();

    runtime.simulate_mouse_down(0, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
    runtime.simulate_mouse_up(1, 0, MouseButton::Left);

    runtime.simulate_key(KeyCode::Right);
    assert_eq!(doc.selected_text().as_deref(), Some("ab"));

    runtime
        .simulate_key_with_modifiers(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::CONTROL);
    assert_eq!(doc.selected_text().as_deref(), Some("ab"));
}

/// `Debug` must not read the arena.
///
/// It is reachable from inside a held `nodes` guard — a `tracing::error!("{doc:?}")` in a
/// listener does exactly that — so an impl printing node count would take shard locks
/// under that guard and deadlock instead of returning. Formatting under a real guard is
/// the only way to assert it does not, and the failure mode is a hang, so the format runs
/// on another thread against a timeout.
#[test]
fn debug_does_not_touch_the_arena() {
    let doc = Document::new();
    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();

    let guard = doc.inner.nodes.get_mut(&child).unwrap();

    let (tx, rx) = std::sync::mpsc::channel();
    let probe = doc.clone();
    std::thread::spawn(move || {
        let _ = tx.send(format!("{probe:?}"));
    });

    let rendered = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("Debug deadlocked against a held arena guard");
    drop(guard);

    assert!(rendered.starts_with("Document {"), "got {rendered}");
    assert!(rendered.contains("nodes_allocated"), "got {rendered}");
}

/// The count is allocations, not live nodes, and the field name has to keep saying so —
/// `NodeId` indices come from a monotonic counter and are never reused, so removing a
/// subtree cannot decrement it.
#[test]
fn debug_reports_allocations_not_live_nodes() {
    let doc = Document::new();
    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();
    let before = format!("{doc:?}");

    doc.remove_node(child).unwrap();

    assert!(doc.node(child).is_none());
    assert_eq!(format!("{doc:?}"), before);
}

// ---------------------------------------------------------------------------
// Instrumentation
// ---------------------------------------------------------------------------

/// Flattens a span's fields to `name=value` strings, whatever their type.
#[derive(Default)]
struct SpanFields(Vec<String>);

impl tracing::field::Visit for SpanFields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push(format!("{}={value:?}", field.name()));
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0.push(format!("{}={value}", field.name()));
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0.push(format!("{}={value}", field.name()));
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0.push(format!("{}={value}", field.name()));
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.push(format!("{}={value}", field.name()));
    }
}

/// A span's name paired with its flattened fields.
type RecordedSpan = (String, Vec<String>);

/// Collects closed spans with their fields.
///
/// Fields set after creation — `layout`'s `skipped` and `nodes`, `animation_upkeep`'s
/// counts — arrive through `on_record` rather than `on_new_span`, so a span is only
/// published once it closes and every field has landed.
#[derive(Clone, Default)]
struct SpanRecorder {
    open: Arc<Mutex<HashMap<tracing::span::Id, RecordedSpan>>>,
    closed: Arc<Mutex<Vec<RecordedSpan>>>,
    events: Arc<Mutex<Vec<Vec<String>>>>,
}

impl SpanRecorder {
    /// The recorded field lists of every span with `name`, in close order.
    fn named(&self, name: &str) -> Vec<Vec<String>> {
        let closed = match self.closed.lock() {
            Ok(closed) => closed,
            Err(_) => return Vec::new(),
        };
        closed
            .iter()
            .filter(|(span, _)| span == name)
            .map(|(_, fields)| fields.clone())
            .collect()
    }

    /// The recorded fields of every event with `message`, in order.
    fn events(&self, message: &str) -> Vec<Vec<String>> {
        let message = format!("message={message}");
        let events = match self.events.lock() {
            Ok(events) => events,
            Err(_) => return Vec::new(),
        };
        events
            .iter()
            .filter(|fields| fields.contains(&message))
            .cloned()
            .collect()
    }
}

thread_local! {
    /// The recorder collecting on this thread, if a span test is running here.
    static ACTIVE_RECORDER: std::cell::RefCell<Option<SpanRecorder>> =
        const { std::cell::RefCell::new(None) };
}

/// Routes spans to whichever recorder is active on the *current* thread.
///
/// A global subscriber rather than a scoped one, because `tracing` evaluates a callsite's
/// `Interest` once, globally, against the global dispatcher — a `with_default` subscriber
/// is never consulted for a callsite already cached as `never`, which is what hundreds of
/// unrelated rendering tests cache it as before a span test starts. Testing instrumentation
/// therefore requires owning the global subscriber for the whole binary.
struct ForwardingLayer;

impl<S> tracing_subscriber::Layer<S> for ForwardingLayer
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    /// Never cache. Whether a span is wanted depends on which thread asks and on whether a
    /// test is running there, so the answer cannot be a per-callsite constant.
    fn register_callsite(&self, _meta: &tracing::Metadata<'_>) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }

    /// Keeps the cost off the other ~500 tests: with no recorder on this thread no span is
    /// ever constructed, so instrumenting the render path does not tax the whole suite.
    fn enabled(
        &self,
        _meta: &tracing::Metadata<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        ACTIVE_RECORDER.with(|active| active.borrow().is_some())
    }

    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = SpanFields::default();
        attrs.record(&mut fields);
        let name = attrs.metadata().name().to_string();
        ACTIVE_RECORDER.with(|active| {
            if let Some(recorder) = &*active.borrow()
                && let Ok(mut open) = recorder.open.lock()
            {
                open.insert(id.clone(), (name, fields.0));
            }
        });
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = SpanFields::default();
        values.record(&mut fields);
        ACTIVE_RECORDER.with(|active| {
            if let Some(recorder) = &*active.borrow()
                && let Ok(mut open) = recorder.open.lock()
                && let Some(entry) = open.get_mut(id)
            {
                entry.1.extend(fields.0);
            }
        });
    }

    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = SpanFields::default();
        event.record(&mut fields);
        ACTIVE_RECORDER.with(|active| {
            if let Some(recorder) = &*active.borrow()
                && let Ok(mut events) = recorder.events.lock()
            {
                events.push(fields.0);
            }
        });
    }

    fn on_close(&self, id: tracing::span::Id, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        ACTIVE_RECORDER.with(|active| {
            if let Some(recorder) = &*active.borrow() {
                let entry = recorder.open.lock().ok().and_then(|mut o| o.remove(&id));
                if let Some(entry) = entry
                    && let Ok(mut closed) = recorder.closed.lock()
                {
                    closed.push(entry);
                }
            }
        });
    }
}

/// Run `body` with span recording enabled on this thread.
fn recording_spans(body: impl FnOnce()) -> SpanRecorder {
    use tracing_subscriber::prelude::*;

    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let _ = tracing_subscriber::registry()
            .with(ForwardingLayer)
            .try_init();
    });

    let recorder = SpanRecorder::default();
    ACTIVE_RECORDER.with(|active| *active.borrow_mut() = Some(recorder.clone()));
    body();
    ACTIVE_RECORDER.with(|active| *active.borrow_mut() = None);
    recorder
}

fn instrumented_scene() -> (Document, HeadlessRuntime) {
    let doc = Document::new();
    let text = doc.create_text("hello");
    doc.append_child(doc.root(), text).unwrap();
    let runtime = HeadlessRuntime::new(doc.clone(), 20, 5);
    (doc, runtime)
}

#[test]
fn detailed_frames_log_their_paint_and_diff_profiles() {
    for detail in [PerformanceDetail::Basic, PerformanceDetail::Detailed] {
        let recorder = recording_spans(|| {
            let (doc, mut runtime) = instrumented_scene();
            doc.set_performance_detail(detail);
            // The first frame has nothing to diff against.
            runtime.render_flushed().unwrap();
            runtime.render_flushed().unwrap();
        });

        let paint = recorder.events("paint profile");
        let diff = recorder.events("diff profile");
        if detail.is_detailed() {
            assert_eq!(paint.len(), 2);
            assert!(paint[0].iter().any(|field| field == "glyphs_written=5"));
            assert_eq!(diff.len(), 1);
            assert!(diff[0].iter().any(|field| field == "rows=5"));
        } else {
            assert!(paint.is_empty());
            assert!(diff.is_empty());
        }
    }
}

/// One layout and one render span per frame — and neither on a per-node path, which is
/// what the counts assert: a span per node would make these scale with the tree.
#[test]
fn a_frame_emits_one_layout_and_one_render_span() {
    let recorder = recording_spans(|| {
        let (_doc, mut runtime) = instrumented_scene();
        runtime.render().unwrap();
    });

    assert_eq!(recorder.named("layout").len(), 1);
    assert_eq!(recorder.named("render").len(), 1);
}

/// The layout span reports the fast path it took, so a frame that skipped relayout is
/// distinguishable from one that did the work — the single most useful thing to know
/// when a frame is slower than expected.
#[test]
fn layout_span_reports_the_skipped_fast_path() {
    let recorder = recording_spans(|| {
        let (_doc, mut runtime) = instrumented_scene();
        runtime.render().unwrap();
        runtime.render().unwrap();
    });

    let layouts = recorder.named("layout");
    assert_eq!(layouts.len(), 2);
    assert!(
        layouts[0].contains(&"skipped=false".to_string()),
        "{layouts:?}"
    );
    assert!(layouts[0].contains(&"nodes=2".to_string()), "{layouts:?}");
    // Nothing changed, so the second frame takes the fast path and never walks the tree.
    assert!(
        layouts[1].contains(&"skipped=true".to_string()),
        "{layouts:?}"
    );
    assert!(
        !layouts[1].iter().any(|f| f.starts_with("nodes=")),
        "a skipped pass must not report a node count: {layouts:?}"
    );
}

/// Dispatch carries the event kind and target, so a span tells you *which* event ran
/// rather than only that one did.
#[test]
fn dispatch_span_carries_kind_and_target() {
    let recorder = recording_spans(|| {
        let doc = Document::new();
        let input = doc.create_input("");
        doc.append_child(doc.root(), input).unwrap();
        let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 5);
        runtime.render().unwrap();
        doc.focus(input).unwrap();
        runtime.simulate_key(KeyCode::Char('a'));
    });

    let dispatches = recorder.named("dispatch");
    assert!(
        dispatches
            .iter()
            .any(|fields| fields.iter().any(|f| f == "kind=KeyPress")),
        "{dispatches:?}"
    );
    assert!(
        dispatches
            .iter()
            .all(|fields| fields.iter().any(|f| f.starts_with("target="))),
        "{dispatches:?}"
    );
}

/// The animation span counts what a tick *settled*, so a frame where a transition
/// finished is distinguishable from the overwhelmingly common frame where none did.
#[test]
fn animation_upkeep_span_counts_what_it_settled() {
    let recorder = recording_spans(|| {
        let doc = Document::new();
        let child = doc.create_box();
        doc.append_child(doc.root(), child).unwrap();
        doc.set_transition(
            child,
            TransitionConfig::new(
                TransitionProperty::Opacity,
                Duration::from_millis(100),
                Easing::Linear,
            ),
        )
        .unwrap();

        let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 5);
        runtime.render().unwrap();
        doc.update_style(child, |style| style.opacity(0.0)).unwrap();

        // Mid-flight: the transition is running, so this tick settles nothing.
        runtime.advance_time(Duration::from_millis(50));
        // Past the end: this tick settles it.
        runtime.advance_time(Duration::from_millis(100));
    });

    let ticks = recorder.named("animation_upkeep");
    assert_eq!(ticks.len(), 2, "{ticks:?}");
    assert!(
        ticks[0].contains(&"finished_transitions=0".to_string()),
        "{ticks:?}"
    );
    assert!(
        ticks[1].contains(&"finished_transitions=1".to_string()),
        "{ticks:?}"
    );
}

/// The counters that replaced a per-node span.
///
/// A steady-state frame must miss the cache **zero** times: the cache holds every resolved
/// style until something invalidates it. This is the property the whole "counters, not
/// spans" decision rests on, and the number a devtools consumer is meant to watch.
#[test]
fn steady_state_frames_never_miss_the_style_cache() {
    let doc = Document::new();
    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();
    let text = doc.create_text("hello");
    doc.append_child(child, text).unwrap();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 5);

    // The first frame populates a cold cache, so it misses by construction.
    runtime.render().unwrap();

    for frame in 0..5 {
        runtime.render().unwrap();
        let metrics = doc.performance_snapshot().latest.unwrap();
        assert_eq!(
            metrics.style_cache_misses, 0,
            "frame {frame} missed the style cache"
        );
    }
}

/// A style change invalidates the subtree, so the next frame recomputes — and the frame
/// after that is clean again. A miss count that stayed high would mean the cache never
/// re-warmed, which is the failure this number exists to surface.
#[test]
fn a_style_change_costs_exactly_one_missing_frame() {
    let doc = Document::new();
    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 5);

    runtime.render().unwrap();
    runtime.render().unwrap();
    assert_eq!(
        doc.performance_snapshot()
            .latest
            .unwrap()
            .style_cache_misses,
        0
    );

    doc.update_style(child, |style| style.opacity(0.5)).unwrap();
    runtime.render().unwrap();
    assert!(
        doc.performance_snapshot()
            .latest
            .unwrap()
            .style_cache_misses
            > 0,
        "a style change must show up as a cache miss"
    );

    runtime.render().unwrap();
    assert_eq!(
        doc.performance_snapshot()
            .latest
            .unwrap()
            .style_cache_misses,
        0,
        "the cache must re-warm after one frame"
    );
}

/// Resolution is once per node per frame, in the paint-order walk. Pinning the ratio is what
/// would catch a change that silently reintroduced a second resolve per node, which is the
/// regression `paint_order.rs` is written to avoid.
#[test]
fn style_resolution_is_once_per_node_per_frame() {
    for extra_nodes in [0, 4, 20] {
        let doc = Document::new();
        for _ in 0..extra_nodes {
            let node = doc.create_box();
            doc.append_child(doc.root(), node).unwrap();
        }
        let mut runtime = HeadlessRuntime::new(doc.clone(), 20, 5);

        runtime.render().unwrap();
        runtime.render().unwrap();

        // Root plus the children, all visible.
        let nodes = (extra_nodes + 1) as u64;
        assert_eq!(
            doc.performance_snapshot().latest.unwrap().style_resolves,
            nodes,
            "{nodes} nodes"
        );
    }
}

/// `node_count` is live where the `Debug` allocation counter is monotonic. Asserting both
/// in one test is the point: they answer different questions and are easy to confuse.
#[test]
fn node_count_is_live_and_allocation_count_is_not() {
    let doc = Document::new();
    // The permanent root is a node.
    assert_eq!(doc.node_count(), 1);

    let child = doc.create_box();
    doc.append_child(doc.root(), child).unwrap();
    let grandchild = doc.create_text("hi");
    doc.append_child(child, grandchild).unwrap();
    assert_eq!(doc.node_count(), 3);

    let allocated_before = format!("{doc:?}");

    // Destroys the subtree, so both the child and its grandchild go.
    doc.remove_node(child).unwrap();
    assert_eq!(doc.node_count(), 1);
    assert_eq!(
        format!("{doc:?}"),
        allocated_before,
        "allocations are monotonic and must not follow the live count down"
    );
}

/// An orphan is allocated and costs memory, so it counts. Worth pinning because "node
/// count" reads like "nodes in the tree", and the arena is the source of truth instead.
#[test]
fn node_count_includes_nodes_never_attached() {
    let doc = Document::new();
    let _orphan = doc.create_box();

    assert_eq!(doc.node_count(), 2);
    assert!(doc.children(doc.root()).is_empty());
}

// ---------------------------------------------------------------------------
// Snapshots
// ---------------------------------------------------------------------------

/// The property the whole API exists for. Every accessor is individually correct and
/// individually locked; only a snapshot promises they agree with each other.
///
/// A mutating thread runs flat out while snapshots are taken in a loop, and each snapshot
/// is checked for internal closure: every listed child present, every non-root parent
/// present. Reading the same data through `node` per node would fail this, which is
/// exactly why `snapshot` is not a convenience wrapper over it.
#[test]
fn snapshot_is_internally_consistent_under_concurrent_mutation() {
    let doc = Document::new();
    let host = doc.create_box();
    doc.append_child(doc.root(), host).unwrap();

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mutator = {
        let doc = doc.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let child = doc.create_box();
                doc.append_child(host, child).unwrap();
                let grandchild = doc.create_text("x");
                doc.append_child(child, grandchild).unwrap();
                doc.remove_node(child).unwrap();
            }
        })
    };

    for _ in 0..300 {
        let snapshot = doc.snapshot();
        let present: std::collections::HashSet<_> = snapshot.nodes.iter().map(|n| n.id).collect();

        for node in &snapshot.nodes {
            for child in &node.children {
                assert!(
                    present.contains(child),
                    "node {:?} lists child {child:?}, which is missing from the same snapshot",
                    node.id
                );
            }
            if node.id != snapshot.root {
                let parent = node
                    .parent
                    .expect("a non-root node in the tree has a parent");
                assert!(
                    present.contains(&parent),
                    "node {:?} has parent {parent:?}, missing from the same snapshot",
                    node.id
                );
            }
        }
    }

    stop.store(true, Ordering::Relaxed);
    mutator.join().unwrap();
}

/// Declared and computed are different questions, and only the pair answers "where did
/// this value come from". A node that sets nothing still resolves to something, and that
/// gap is the one an inspector renders.
#[test]
fn snapshot_carries_declared_style_apart_from_resolved() {
    let doc = Document::new();
    let parent = doc.create_box();
    let child = doc.create_box();
    doc.append_child(doc.root(), parent).unwrap();
    doc.append_child(parent, child).unwrap();

    doc.update_style(parent, |s| s.color(Color::red())).unwrap();
    doc.update_style(child, |s| s.inherit_color()).unwrap();

    let snapshot = doc.snapshot();
    let node = |id| {
        snapshot
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("node is in the snapshot")
    };

    // The child declared *inheritance*, not a color — a fact `resolved` has thrown away.
    assert!(matches!(node(child).style.color, StyleValue::Inherit));
    assert!(matches!(node(parent).style.color, StyleValue::Set(_)));
    assert_eq!(node(child).resolved.color, node(parent).resolved.color);

    // And a node that declared nothing at all still resolves to a color.
    assert!(matches!(node(doc.root()).style.color, StyleValue::Unset));
}

/// Orphans are the one place `snapshot` and `snapshot_node` deliberately disagree: a tree
/// walk cannot reach a node with no parent, but addressing it directly can.
#[test]
fn snapshot_walks_the_tree_while_snapshot_node_reaches_orphans() {
    let doc = Document::new();
    let attached = doc.create_box();
    doc.append_child(doc.root(), attached).unwrap();
    let orphan = doc.create_box();

    let snapshot = doc.snapshot();
    assert_eq!(snapshot.nodes.len(), 2);
    assert!(!snapshot.nodes.iter().any(|n| n.id == orphan));

    // The difference between the two counts is exactly the orphan.
    assert_eq!(doc.node_count() - snapshot.nodes.len(), 1);

    let node = doc.snapshot_node(orphan).expect("orphans are addressable");
    assert_eq!(node.parent, None);

    // And a node that has been destroyed is not addressable at all.
    doc.remove_node(attached).unwrap();
    assert!(doc.snapshot_node(attached).is_none());
}

/// Document order, not arena order: a node comes immediately before its own subtree, and
/// siblings follow child order. An inspector renders this list top to bottom.
#[test]
fn snapshot_nodes_are_in_depth_first_document_order() {
    let doc = Document::new();
    let first = doc.create_box();
    let second = doc.create_box();
    doc.append_child(doc.root(), first).unwrap();
    doc.append_child(doc.root(), second).unwrap();
    // Created after both, so arena order would put it last.
    let nested = doc.create_text("deep");
    doc.append_child(first, nested).unwrap();

    let order: Vec<_> = doc.snapshot().nodes.iter().map(|n| n.id).collect();
    assert_eq!(order, vec![doc.root(), first, nested, second]);
}

/// The runtime state a snapshot joins onto nodes lives in five separate lock-guarded maps
/// keyed by `NodeId`. This asserts the join lands on the right node rather than the right
/// count of nodes.
#[test]
fn snapshot_joins_runtime_state_onto_the_right_nodes() {
    let doc = Document::new();
    let scroller = doc.create_box();
    let focusable = doc.create_box();
    let disabled_parent = doc.create_box();
    let disabled_child = doc.create_box();
    doc.append_child(doc.root(), scroller).unwrap();
    doc.append_child(doc.root(), focusable).unwrap();
    doc.append_child(doc.root(), disabled_parent).unwrap();
    doc.append_child(disabled_parent, disabled_child).unwrap();

    doc.update_style(scroller, |s| {
        s.flex_direction(FlexDirection::Column);
        s.overflow_y(Overflow::Scroll);
    })
    .unwrap();
    for i in 0..8 {
        let line = doc.create_text(format!("line{i}"));
        doc.append_child(scroller, line).unwrap();
    }
    doc.compute_layout(10, 4).unwrap();
    doc.scroll_to(scroller, 0, 2).unwrap();

    doc.set_focusable(focusable, true).unwrap();
    doc.focus(focusable).unwrap();
    doc.set_disabled(disabled_parent, true).unwrap();

    let snapshot = doc.snapshot();
    let node = |id| {
        snapshot
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("node is in the snapshot")
    };

    assert_eq!(snapshot.focused, Some(focusable));
    assert!(node(focusable).focused);
    assert!(!node(scroller).focused);

    // Focusable is the property that was set, not the verdict — the disabled node was
    // made focusable and stays so, even though it can no longer actually take focus.
    doc.set_focusable(disabled_parent, true).unwrap();
    let snapshot = doc.snapshot();
    let node = |id| {
        snapshot
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("node is in the snapshot")
    };
    assert!(node(disabled_parent).focusable);
    assert!(node(disabled_parent).effectively_disabled);
    assert!(!node(scroller).focusable);

    assert_eq!(node(scroller).scroll.y, 2);
    assert_eq!(node(focusable).scroll.y, 0);

    // Disabled is declared on the parent only; effectively-disabled is inherited by the
    // child, which is the distinction that decides whether it can be interacted with.
    assert!(node(disabled_parent).disabled);
    assert!(node(disabled_parent).effectively_disabled);
    assert!(!node(disabled_child).disabled);
    assert!(node(disabled_child).effectively_disabled);

    // Nothing traps focus, so nothing is inert.
    assert_eq!(snapshot.focus_context, doc.root());
    assert_eq!(snapshot.focus_context_depth, 1);
    assert!(snapshot.nodes.iter().all(|n| !n.inert));
}

/// Inert is derived during the descent rather than by walking rootward per node, so it is
/// worth pinning that the derivation matches: everything outside the context subtree is
/// inert, including the context's own ancestors.
#[test]
fn snapshot_marks_everything_outside_the_focus_context_inert() {
    let doc = Document::new();
    let outside = doc.create_box();
    let modal = doc.create_box();
    let inside = doc.create_box();
    doc.append_child(doc.root(), outside).unwrap();
    doc.append_child(doc.root(), modal).unwrap();
    doc.append_child(modal, inside).unwrap();

    doc.update_style(modal, |s| s.stacking_context(true))
        .unwrap();
    doc.push_focus_context(modal).unwrap();

    let snapshot = doc.snapshot();
    let inert = |id| {
        snapshot
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("node is in the snapshot")
            .inert
    };

    assert_eq!(snapshot.focus_context, modal);
    assert_eq!(snapshot.focus_context_depth, 2);
    assert!(!inert(modal));
    assert!(!inert(inside));
    assert!(inert(outside));
    // The root is an ancestor of the context, and is inert all the same.
    assert!(inert(doc.root()));

    // And it agrees with the per-node accessor it was derived instead of calling.
    for node in &snapshot.nodes {
        assert_eq!(node.inert, doc.is_inert(node.id).unwrap());
    }
}

/// `set_focusable` paints nothing, so not scheduling a frame would be defensible — and
/// would make the change invisible to every `on_post_frame` observer until something
/// unrelated happened to render. It schedules one deliberately, and this is the only place
/// that can prove it: the headless runtime renders on demand rather than on notification,
/// so no headless test can tell the two apart.
#[tokio::test]
async fn set_focusable_notifies_so_the_change_is_observable() {
    let doc = Document::new();
    let button = doc.create_box();
    doc.append_child(doc.root(), button).unwrap();

    // Drain the permit the append left behind, so the next wait can only be woken by
    // `set_focusable` itself.
    let notified = doc.inner.notify.notified();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .unwrap();

    let notified = doc.inner.notify.notified();
    doc.set_focusable(button, true).unwrap();
    tokio::time::timeout(Duration::from_millis(100), notified)
        .await
        .expect("set_focusable schedules a frame so the change can be observed");

    assert!(doc.snapshot_node(button).unwrap().focusable);
}

// -- Pointer drag -------------------------------------------------------------

/// A row of text on a 10×2 screen inside `outer`, with `inner` around the first four cells.
fn drag_scene(doc: &Document) -> (NodeId, NodeId) {
    let outer = doc.create_box();
    doc.append_child(doc.root(), outer).unwrap();
    let inner = doc.create_box();
    doc.append_child(outer, inner).unwrap();
    let text = doc.create_text("abcd");
    doc.append_child(inner, text).unwrap();
    let rest = doc.create_text("efghij");
    doc.append_child(outer, rest).unwrap();
    (outer, inner)
}

type DragLog = Arc<Mutex<Vec<(DragPhase, i32, i32, i32, NodeId)>>>;

fn record_drags(doc: &Document, node: NodeId) -> DragLog {
    let log = DragLog::default();
    let seen = log.clone();
    doc.on_drag(node, move |event| {
        seen.lock().unwrap().push((
            event.phase,
            event.x,
            event.y,
            event.origin_x,
            event.target(),
        ));
    })
    .unwrap();
    log
}

#[test]
fn a_drag_reports_each_move_and_its_end_to_the_node_that_took_it() {
    let doc = Document::new();
    let (_, inner) = drag_scene(&doc);
    let drags = record_drags(&doc, inner);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    runtime.simulate_mouse_down(1, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(3, 0, MouseButton::Left);
    // Off the node and off its row: the node that took the press keeps the drag.
    runtime.simulate_mouse_drag_move(8, 1, MouseButton::Left);
    runtime.simulate_mouse_up(9, 1, MouseButton::Left);

    assert_eq!(
        *drags.lock().unwrap(),
        vec![
            (DragPhase::Move, 3, 0, 1, inner),
            (DragPhase::Move, 8, 1, 1, inner),
            (DragPhase::End, 9, 1, 1, inner),
        ]
    );
}

#[test]
fn a_press_that_never_moves_is_a_click_and_no_drag() {
    let doc = Document::new();
    let (_, inner) = drag_scene(&doc);
    let drags = record_drags(&doc, inner);
    let clicks = Arc::new(AtomicUsize::new(0));
    {
        let clicks = clicks.clone();
        doc.on_click(inner, move |_| {
            clicks.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    runtime.simulate_click(1, 0);
    assert!(drags.lock().unwrap().is_empty());
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    // Moving away and back still makes it a drag, so the release is no click.
    runtime.simulate_mouse_down(1, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(2, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(1, 0, MouseButton::Left);
    runtime.simulate_mouse_up(1, 0, MouseButton::Left);
    assert_eq!(clicks.load(Ordering::SeqCst), 1);
}

#[test]
fn the_nearest_drag_listener_takes_the_press_and_the_drag_does_not_bubble() {
    let doc = Document::new();
    let (outer, inner) = drag_scene(&doc);
    let outer_drags = record_drags(&doc, outer);
    let inner_drags = record_drags(&doc, inner);
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    runtime.simulate_mouse_drag((1, 0), (2, 0));
    assert_eq!(inner_drags.lock().unwrap().len(), 2);
    assert!(outer_drags.lock().unwrap().is_empty());

    // Outside `inner`, the press goes up to `outer`.
    runtime.simulate_mouse_drag((6, 0), (7, 0));
    assert_eq!(outer_drags.lock().unwrap().len(), 2);
}

#[test]
fn a_press_taken_for_dragging_leaves_the_selection_alone_but_still_sends_mouse_down_and_up() {
    let doc = Document::new();
    let (_, inner) = drag_scene(&doc);
    record_drags(&doc, inner);
    let buttons = Arc::new(AtomicUsize::new(0));
    {
        let buttons = buttons.clone();
        doc.on_mouse_down(inner, move |_| {
            buttons.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }
    {
        let buttons = buttons.clone();
        doc.on_mouse_up(inner, move |_| {
            buttons.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    }
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    // Outside `inner` a drag still selects.
    runtime.simulate_mouse_drag((5, 0), (8, 0));
    let selected = doc.selection();
    assert!(selected.is_some());

    // Inside it, the press neither clears that selection nor starts another.
    runtime.simulate_mouse_drag((0, 0), (3, 0));
    assert_eq!(doc.selection(), selected);
    assert_eq!(buttons.load(Ordering::SeqCst), 2);
}

#[test]
fn a_disabled_node_takes_no_drag() {
    let doc = Document::new();
    let (_, inner) = drag_scene(&doc);
    let drags = record_drags(&doc, inner);
    doc.set_disabled(inner, true).unwrap();
    let mut runtime = HeadlessRuntime::new(doc.clone(), 10, 2);
    runtime.render().unwrap();

    runtime.simulate_mouse_drag((1, 0), (3, 0));
    assert!(drags.lock().unwrap().is_empty());
}

#[test]
fn a_scrollbar_press_grabs_the_bar_instead_of_starting_a_drag() {
    let (doc, mut runtime, container) = scrollbar_drag_setup();
    let drags = record_drags(&doc, container);

    runtime.simulate_mouse_down(4, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(4, 1, MouseButton::Left);
    runtime.simulate_mouse_up(4, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(container).y, 2);
    assert!(drags.lock().unwrap().is_empty());

    runtime.simulate_mouse_drag((0, 0), (1, 1));
    assert_eq!(drags.lock().unwrap().len(), 2);
}

/// `content` wrapping in a column ten cells wide.
fn wrapped_text(content: &str) -> (HeadlessRuntime, NodeId) {
    let doc = Document::new();
    let mut column = Style::new();
    column.flex_direction(FlexDirection::Column);
    column.align_items(AlignItems::FlexStart);
    doc.set_style(doc.root(), &column).unwrap();
    let text = doc.create_text(content);
    let mut wrap = Style::new();
    wrap.text_wrap(TextWrap::Wrap);
    doc.set_style(text, &wrap).unwrap();
    doc.append_child(doc.root(), text).unwrap();
    let mut runtime = HeadlessRuntime::new(doc, 10, 4);
    runtime.render().unwrap();
    (runtime, text)
}

#[test]
fn wrapped_text_paints_a_row_per_wrapped_line() {
    let (mut runtime, text) = wrapped_text("the quick brown fox");
    assert_eq!(row_text(&runtime, 0, 10), "the quick ");
    assert_eq!(row_text(&runtime, 1, 10), "brown fox ");

    runtime.document().set_style(text, &Style::new()).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 10), "the quick ");
    assert_eq!(row_text(&runtime, 1, 10), "          ");
}

#[test]
fn a_drag_over_a_soft_break_selects_and_copies_without_a_newline() {
    let (mut runtime, _) = wrapped_text("the quick brown fox");
    runtime.simulate_mouse_drag((4, 0), (4, 1));
    let doc = runtime.document().clone();
    assert_eq!(doc.selected_text().as_deref(), Some("quick brown"));
    for (x, y) in [(4, 0), (8, 0), (0, 1), (4, 1)] {
        assert!(doc.selection_contains(x, y), "({x}, {y})");
    }
    for (x, y) in [(3, 0), (5, 1)] {
        assert!(!doc.selection_contains(x, y), "({x}, {y})");
    }
}

#[test]
fn text_offset_at_finds_the_glyph_on_a_wrapped_row() {
    let (runtime, text) = wrapped_text("the quick brown fox");
    let doc = runtime.document();
    let at = |x, y| {
        doc.text_offset_at(x, y)
            .map(|point| (point.node, point.offset))
    };
    assert_eq!(at(4, 0), Some((text, 4)));
    assert_eq!(at(0, 1), Some((text, 10)));
    assert_eq!(at(8, 1), Some((text, 18)));
    assert_eq!(at(9, 1), None, "past the row's last glyph");
    assert_eq!(at(0, 2), None, "below the text");

    let (runtime, text) = wrapped_text("the quick a");
    let doc = runtime.document();
    assert_eq!(doc.text_offset_at(0, 1).map(|point| point.node), Some(text));
    assert_eq!(
        doc.text_offset_at(3, 1),
        None,
        "inside the node, past the short row"
    );
}

#[test]
fn text_offset_at_answers_on_both_cells_of_a_wide_glyph() {
    let (runtime, text) = wrapped_text("a世b");
    let doc = runtime.document();
    let at = |x| {
        doc.text_offset_at(x, 0)
            .map(|point| (point.node, point.offset))
    };
    assert_eq!(at(1), Some((text, 1)));
    assert_eq!(at(2), Some((text, 1)));
    assert_eq!(at(3), Some((text, 4)));
}

#[test]
fn text_offset_at_misses_text_another_node_covers() {
    let (mut runtime, _) = wrapped_text("the quick brown fox");
    let doc = runtime.document().clone();
    let cover = doc.create_box();
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Cells(3));
    style.height(Length::Cells(1));
    style.background(Color::blue());
    doc.set_style(cover, &style).unwrap();
    doc.append_child(doc.root(), cover).unwrap();
    runtime.render().unwrap();
    assert_eq!(doc.text_offset_at(1, 0), None);
    assert!(doc.text_offset_at(4, 0).is_some());
}

#[test]
fn a_drag_past_a_wrapped_rows_end_selects_to_that_end() {
    // "one two " over "three four".
    let (mut runtime, _) = wrapped_text("one two three four");
    let doc = runtime.document().clone();
    runtime.simulate_mouse_drag((0, 0), (9, 0));
    assert_eq!(doc.selected_text().as_deref(), Some("one two "));
    runtime.simulate_mouse_drag((4, 1), (9, 0));
    assert_eq!(doc.selected_text().as_deref(), Some(" three"));
}

#[test]
fn shift_down_extends_a_selection_to_the_next_wrapped_row() {
    let (mut runtime, _) = wrapped_text("the quick brown fox");
    runtime.simulate_mouse_drag((0, 0), (2, 0));
    assert_eq!(runtime.document().selected_text().as_deref(), Some("the"));
    runtime.simulate_key_with_modifiers(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(
        runtime.document().selected_text().as_deref(),
        Some("the quick bro")
    );
    runtime.simulate_key_with_modifiers(KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!(runtime.document().selected_text().as_deref(), Some("the"));
}

/// A focused, wrapping multiline input ten cells wide, which lays "one two three four" out as
/// "one two " (offsets 0..8) over "three four" (8..18).
fn wrapped_input(value: &str, height: u16) -> (HeadlessRuntime, NodeId) {
    let doc = Document::new();
    doc.update_style(doc.root(), |style| {
        style.align_items(AlignItems::FlexStart);
    })
    .unwrap();
    let input = doc.create_input(value);
    doc.append_child(doc.root(), input).unwrap();
    doc.set_input_multiline(input, true).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(10));
    style.height(Length::Cells(height));
    style.text_wrap(TextWrap::Wrap);
    style.selection_bg(Color::red());
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();
    let mut runtime = HeadlessRuntime::new(doc, 12, 4);
    runtime.render().unwrap();
    (runtime, input)
}

fn cursor_cell(runtime: &mut HeadlessRuntime) -> (i32, i32) {
    runtime.render().unwrap();
    let cursor = runtime.cursor().unwrap();
    (cursor.x, cursor.y)
}

#[test]
fn a_wrapping_input_paints_its_rows_and_places_the_cursor_on_them() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    assert_eq!(row_text(&runtime, 0, 10), "one two   ");
    assert_eq!(row_text(&runtime, 1, 10), "three four");

    let doc = runtime.document().clone();
    doc.set_input_cursor(input, 8).unwrap();
    runtime.render().unwrap();
    assert_eq!(cursor_cell(&mut runtime), (0, 1));
    doc.set_input_cursor(input, 18).unwrap();
    runtime.render().unwrap();
    // A full last row leaves the cursor on its last column, and nothing scrolls sideways.
    assert_eq!(cursor_cell(&mut runtime), (9, 1));
    assert_eq!(doc.scroll_offset(input).x, 0);
}

#[test]
fn a_wrapping_input_scrolls_by_wrapped_rows_to_keep_the_cursor_visible() {
    let (mut runtime, input) = wrapped_input("one two three four", 1);
    runtime.document().set_input_cursor(input, 18).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 10), "three four");
    assert_eq!(cursor_cell(&mut runtime), (9, 0));
}

#[test]
fn home_and_end_move_to_the_ends_of_the_wrapped_row() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    let doc = runtime.document().clone();

    doc.set_input_cursor(input, 0).unwrap();
    runtime.simulate_key(KeyCode::End);
    assert_eq!(doc.input_cursor(input).unwrap(), 8);
    assert_eq!(cursor_cell(&mut runtime), (8, 0));
    runtime.simulate_key(KeyCode::Home);
    assert_eq!(doc.input_cursor(input).unwrap(), 0);

    doc.set_input_cursor(input, 11).unwrap();
    runtime.simulate_key(KeyCode::Home);
    assert_eq!(doc.input_cursor(input).unwrap(), 8);
    assert_eq!(cursor_cell(&mut runtime), (0, 1));
    runtime.simulate_key(KeyCode::End);
    assert_eq!(doc.input_cursor(input).unwrap(), 18);

    // Typing at the end of a wrapped row inserts where the cursor was drawn.
    doc.set_input_cursor(input, 0).unwrap();
    runtime.simulate_key(KeyCode::End);
    runtime.simulate_text("x");
    assert_eq!(doc.input_value(input).unwrap(), "one two xthree four");
}

#[test]
fn up_and_down_move_by_wrapped_row_holding_the_goal_column() {
    let (mut runtime, input) = wrapped_input("one two three four\nab", 3);
    let doc = runtime.document().clone();

    doc.set_input_cursor(input, 2).unwrap();
    runtime.simulate_key(KeyCode::Down);
    assert_eq!(doc.input_cursor(input).unwrap(), 10);
    runtime.simulate_key(KeyCode::Down);
    assert_eq!(doc.input_cursor(input).unwrap(), 21);
    runtime.simulate_key(KeyCode::Up);
    assert_eq!(doc.input_cursor(input).unwrap(), 10);

    // A goal column past a wrapped row's end lands at that end, drawn on that row.
    doc.set_input_cursor(input, 17).unwrap();
    runtime.simulate_key(KeyCode::Up);
    assert_eq!(doc.input_cursor(input).unwrap(), 8);
    assert_eq!(cursor_cell(&mut runtime), (8, 0));
    runtime.simulate_key(KeyCode::Down);
    assert_eq!(doc.input_cursor(input).unwrap(), 17);

    doc.set_input_cursor(input, 0).unwrap();
    runtime.simulate_key(KeyCode::PageDown);
    assert_eq!(doc.input_cursor(input).unwrap(), 19);
}

#[test]
fn a_click_past_a_wrapped_rows_end_puts_the_cursor_at_that_end() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    let doc = runtime.document().clone();

    runtime.simulate_click(9, 0);
    assert_eq!(doc.input_cursor(input).unwrap(), 8);
    assert_eq!(cursor_cell(&mut runtime), (8, 0));
    runtime.simulate_click(3, 1);
    assert_eq!(doc.input_cursor(input).unwrap(), 11);
    assert_eq!(cursor_cell(&mut runtime), (3, 1));
}

#[test]
fn a_drag_in_a_wrapping_input_selects_by_wrapped_row() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    let doc = runtime.document().clone();

    // Past the end of a row is on no glyph, so the next row's first one stays out.
    runtime.simulate_mouse_drag((0, 0), (9, 0));
    assert_eq!(doc.input_selection(input).unwrap(), Some(0..8));

    runtime.simulate_mouse_drag((4, 0), (2, 1));
    assert_eq!(doc.input_selection(input).unwrap(), Some(4..11));
    runtime.render().unwrap();
    for (x, y) in [(4, 0), (7, 0), (0, 1), (2, 1)] {
        assert!(runtime.cell(x, y).unwrap().bg.is_some(), "({x}, {y})");
    }
    for (x, y) in [(3, 0), (3, 1)] {
        assert_eq!(runtime.cell(x, y).unwrap().bg, None, "({x}, {y})");
    }
}

#[test]
fn a_masked_wrapping_input_breaks_between_mask_glyphs() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    let doc = runtime.document().clone();
    doc.set_input_mask(input, Some('*')).unwrap();
    doc.set_input_cursor(input, 18).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 10), "**********");
    assert_eq!(row_text(&runtime, 1, 10), "********  ");
    assert_eq!(cursor_cell(&mut runtime), (8, 1));
}

#[test]
fn a_single_line_input_ignores_text_wrap() {
    let (mut runtime, input) = wrapped_input("one two three four", 2);
    let doc = runtime.document().clone();
    doc.set_input_multiline(input, false).unwrap();
    doc.set_input_cursor(input, 0).unwrap();
    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 10), "one two th");
    assert_eq!(row_text(&runtime, 1, 10), "          ");
}

/// A focused multiline input two rows tall, at the top left of a ten-by-four screen.
fn two_row_input(value: &str) -> (HeadlessRuntime, NodeId) {
    let doc = Document::new();
    doc.update_style(doc.root(), |style| {
        style.align_items(AlignItems::FlexStart);
    })
    .unwrap();
    let input = doc.create_input(value);
    doc.append_child(doc.root(), input).unwrap();
    doc.set_input_multiline(input, true).unwrap();
    let mut style = Style::new();
    style.width(Length::Cells(6));
    style.height(Length::Cells(2));
    doc.set_style(input, &style).unwrap();
    doc.focus(input).unwrap();
    let mut runtime = HeadlessRuntime::new(doc, 10, 4);
    runtime.render().unwrap();
    (runtime, input)
}

#[test]
fn an_input_following_its_cursor_reports_the_scroll() {
    let (mut runtime, input) = two_row_input("a\nb");
    let doc = runtime.document().clone();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    doc.on_scroll(input, move |event| {
        sink.lock().unwrap().push((event.x, event.y))
    })
    .unwrap();

    // Both keys land before any layout, so the second row has to scroll in on content the
    // last layout never saw.
    runtime.simulate_key(KeyCode::Enter);
    runtime.simulate_text("c");
    assert_eq!(doc.scroll_offset(input), ScrollOffset { x: 0, y: 1 });
    assert_eq!(*seen.lock().unwrap(), [(0, 1)]);

    runtime.render().unwrap();
    assert_eq!(row_text(&runtime, 0, 6), "b     ");
    assert_eq!(row_text(&runtime, 1, 6), "c     ");
    assert_eq!(doc.scroll_offset(input), ScrollOffset { x: 0, y: 1 });
}

#[test]
fn an_unfocused_inputs_scroll_clamps_when_its_content_shrinks() {
    let (mut runtime, input) = two_row_input("a\nb\nc\nd");
    let doc = runtime.document().clone();
    doc.set_input_cursor(input, 7).unwrap();
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(input), ScrollOffset { x: 0, y: 2 });

    doc.blur();
    doc.set_input_value(input, "a\nb\nc").unwrap();
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(input), ScrollOffset { x: 0, y: 1 });
    assert_eq!(row_text(&runtime, 0, 6), "b     ");
}

#[test]
fn an_input_reports_and_takes_its_scroll_range_whatever_its_overflow() {
    let (mut runtime, input) = two_row_input("a\nb\nc\nd");
    let doc = runtime.document().clone();
    let layout = doc.node(input).unwrap().layout.unwrap();
    assert_eq!((layout.max_scroll_x, layout.max_scroll_y), (0, 2));

    doc.scroll_to(input, 0, 9).unwrap();
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(input), ScrollOffset { x: 0, y: 2 });
    assert_eq!(row_text(&runtime, 0, 6), "c     ");

    // One line wider than the box, with a cell for the cursor after it.
    doc.set_input_value(input, "abcdefgh").unwrap();
    runtime.render().unwrap();
    let layout = doc.node(input).unwrap().layout.unwrap();
    assert_eq!((layout.max_scroll_x, layout.max_scroll_y), (3, 0));

    let (wrapped_runtime, wrapped) = wrapped_input("one two three four", 1);
    let layout = wrapped_runtime
        .document()
        .node(wrapped)
        .unwrap()
        .layout
        .unwrap();
    assert_eq!((layout.max_scroll_x, layout.max_scroll_y), (0, 1));
}

/// A three-row scrolling column holding a two-row input of four lines, then three more rows.
fn input_in_a_scroller(input_overflow: Overflow) -> (HeadlessRuntime, NodeId, NodeId) {
    let doc = Document::new();
    doc.update_style(doc.root(), |style| {
        style.align_items(AlignItems::FlexStart);
    })
    .unwrap();
    let column = doc.create_box();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.overflow_y(Overflow::Scroll);
    style.scrollbar_show(ScrollbarShow::Never);
    style.width(Length::Cells(6));
    style.height(Length::Cells(3));
    doc.set_style(column, &style).unwrap();
    doc.append_child(doc.root(), column).unwrap();

    let input = doc.create_input("a\nb\nc\nd");
    doc.set_input_multiline(input, true).unwrap();
    let mut style = Style::new();
    style.height(Length::Cells(2));
    style.flex_shrink(0.0);
    style.overflow_y(input_overflow);
    style.scrollbar_show(ScrollbarShow::Never);
    doc.set_style(input, &style).unwrap();
    doc.append_child(column, input).unwrap();
    for line in ["x", "y", "z"] {
        let text = doc.create_text(line);
        doc.append_child(column, text).unwrap();
    }
    doc.set_input_cursor(input, 0).unwrap();
    let mut runtime = HeadlessRuntime::new(doc, 10, 4);
    runtime.render().unwrap();
    (runtime, column, input)
}

#[test]
fn the_wheel_scrolls_an_input_set_to_scroll_then_chains_past_its_end() {
    let (mut runtime, column, input) = input_in_a_scroller(Overflow::Scroll);
    let doc = runtime.document().clone();
    for _ in 0..3 {
        runtime.simulate_wheel(0, 0, -1);
    }
    assert_eq!(doc.scroll_offset(input).y, 2);
    assert_eq!(doc.scroll_offset(column).y, 1);
}

#[test]
fn the_wheel_passes_over_an_input_not_set_to_scroll() {
    let (mut runtime, column, input) = input_in_a_scroller(Overflow::Visible);
    let doc = runtime.document().clone();
    runtime.simulate_wheel(0, 0, -1);
    assert_eq!(doc.scroll_offset(input).y, 0);
    assert_eq!(doc.scroll_offset(column).y, 1);
}

#[test]
fn a_wheel_scrolled_input_comes_back_to_its_cursor_on_the_next_motion() {
    let (mut runtime, _, input) = input_in_a_scroller(Overflow::Scroll);
    let doc = runtime.document().clone();
    doc.focus(input).unwrap();
    runtime.simulate_wheel(0, 0, -1);
    runtime.simulate_wheel(0, 0, -1);
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(input).y, 2);
    assert!(!runtime.cursor().unwrap().visible);

    runtime.simulate_key(KeyCode::Right);
    runtime.render().unwrap();
    assert_eq!(doc.scroll_offset(input).y, 0);
    assert!(runtime.cursor().unwrap().visible);
}

#[test]
fn an_input_set_to_scroll_draws_a_bar_that_drags() {
    let (mut runtime, input) = two_row_input("a\nb\nc\nd");
    let doc = runtime.document().clone();
    doc.update_style(input, |style| style.overflow_y(Overflow::Scroll))
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(5, 0).unwrap().text, "█");
    assert_eq!(runtime.cell(5, 1).unwrap().text, "░");

    // A press on the bar grabs it rather than placing the cursor.
    doc.set_input_cursor(input, 0).unwrap();
    runtime.simulate_mouse_down(5, 0, MouseButton::Left);
    runtime.simulate_mouse_drag_move(5, 1, MouseButton::Left);
    runtime.simulate_mouse_up(5, 1, MouseButton::Left);
    assert_eq!(doc.scroll_offset(input).y, 2);
    assert_eq!(doc.input_cursor(input).unwrap(), 0);

    doc.set_input_value(input, "a").unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.cell(5, 0).unwrap().text, " ");
}
