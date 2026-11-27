use std::sync::Arc;
use std::time::Instant;

use crate::document::Document;
use crate::id::{NodeId, NodeSet};
use crate::lock;
use crate::node::{LayoutRect, NodeKindView, ScrollOffset};
use crate::render::grid::ClipRect;
use crate::style::resolution::ResolvedStyle;
use crate::style::{Display, Overflow, ScrollbarShow};

#[derive(Debug, Clone)]
pub(crate) struct PaintEntry {
    pub id: NodeId,
    pub kind: NodeKindView,
    /// The node's screen rectangle, translated by every scrollable ancestor's offset.
    pub layout: LayoutRect,
    /// Shared with the style cache rather than copied: the walk resolves every node
    /// and again every child, and `ResolvedStyle` is large enough that copying it
    /// per entry was a measurable share of the frame.
    pub resolved: Arc<ResolvedStyle>,
    /// The opacity the node paints with: its own multiplied by every ancestor's, so fading a
    /// node fades everything inside it.
    pub opacity: f64,
    /// The intersection of every scrolling/clipping ancestor's viewport. Painting and
    /// hit-testing outside it are dropped.
    pub clip: ClipRect,
    /// When set, this entry is a scrollbar strip rather than the node itself: `layout`
    /// is the strip and painting draws only the bar. It is pushed after the container's
    /// subtree, so the bar overlays the content it scrolls but stays under anything that
    /// paints over the container later. Hit-testing a strip resolves to the container.
    pub scrollbar: Option<ScrollbarPaint>,
    /// The node's own scroll offset, which an Input paints its content by. Zero for every
    /// other kind, whose scrolling moves its children instead.
    pub scroll: ScrollOffset,
}

/// Geometry of one scrollbar strip, computed against the container's viewport.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollbarPaint {
    /// Whether this is the vertical bar (right column) or the horizontal one (bottom row).
    pub vertical: bool,
    /// Cells from the strip start to the thumb.
    pub thumb_start: u16,
    /// Thumb length in cells, at least one.
    pub thumb_len: u16,
    /// The bar's own visibility (0–1), multiplied into the container's opacity when
    /// painting. Below 1 only while a `WhenScrolling` bar is fading out.
    pub alpha: f64,
}

/// How a node's layout rect maps to where it draws: shifted up and left by its scrolling
/// ancestors' offsets, and bounded by its scrolling and clipping ancestors' padding boxes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DrawContext {
    /// Cells subtracted from a layout rect's position.
    pub translation: (i32, i32),
    /// The bound on everything drawn in this context.
    pub clip: ClipRect,
}

impl DrawContext {
    /// The context the root draws in. The grid cuts at its own bounds.
    pub const ROOT: Self = Self {
        translation: (0, 0),
        clip: ClipRect::UNBOUNDED,
    };

    /// The root's context bounded by the terminal, for asking what reaches the screen.
    pub fn screen(width: u16, height: u16) -> Self {
        Self {
            clip: ClipRect::UNBOUNDED
                .bound_x(0, i64::from(width))
                .bound_y(0, i64::from(height)),
            ..Self::ROOT
        }
    }

    /// Where a node laid out at `rect` draws.
    pub fn place(&self, rect: LayoutRect) -> LayoutRect {
        LayoutRect {
            x: rect.x.saturating_sub(self.translation.0),
            y: rect.y.saturating_sub(self.translation.1),
            ..rect
        }
    }

    /// The context a node's children draw in, given where the node itself draws. A `Scroll`
    /// axis shifts them by the node's offset, and a `Scroll` or `Clip` axis bounds them to
    /// its padding box. `offset` is only called for a node that scrolls.
    pub fn children_of(
        self,
        drawn: LayoutRect,
        resolved: &ResolvedStyle,
        offset: impl FnOnce() -> ScrollOffset,
    ) -> Self {
        let mut child = self;
        let viewport = drawn.padding_box(resolved);
        if resolved.overflow_x != Overflow::Visible {
            child.clip = child.clip.bound_x(
                i64::from(viewport.x),
                i64::from(viewport.x) + i64::from(viewport.width),
            );
        }
        if resolved.overflow_y != Overflow::Visible {
            child.clip = child.clip.bound_y(
                i64::from(viewport.y),
                i64::from(viewport.y) + i64::from(viewport.height),
            );
        }
        if resolved.overflow_x == Overflow::Scroll || resolved.overflow_y == Overflow::Scroll {
            let offset = offset();
            if resolved.overflow_x == Overflow::Scroll {
                child.translation.0 += i32::from(offset.x);
            }
            if resolved.overflow_y == Overflow::Scroll {
                child.translation.1 += i32::from(offset.y);
            }
        }
        child
    }
}

/// Buffers the paint-order walk keeps from one frame to the next, so a frame that changes
/// nothing allocates nothing.
#[derive(Debug, Default)]
pub(crate) struct PaintScratch {
    /// The walk's result, in paint order.
    pub entries: Vec<PaintEntry>,
    /// Children waiting to be walked, each container's sorted on top of its ancestors'.
    children: Vec<ChildSlot>,
    ids: Vec<NodeId>,
    focus_path: NodeSet,
    /// Room for a scrollbar strip's text while painting it.
    pub bar_text: String,
}

/// A child in the walk's stack: its sort key, its id, and its already-resolved style.
type ChildSlot = (i32, usize, NodeId, Arc<ResolvedStyle>);

pub(crate) fn paint_order(doc: &Document) -> Vec<PaintEntry> {
    let mut scratch = PaintScratch::default();
    fill_paint_order(doc, &mut scratch);
    scratch.entries
}

/// Walk the tree into `scratch.entries`, reusing the buffers the last walk left.
pub(crate) fn fill_paint_order(doc: &Document, scratch: &mut PaintScratch) {
    scratch.entries.clear();
    scratch.children.clear();
    fill_focused_path(doc, &mut scratch.focus_path);
    let mut walk = Walk {
        doc,
        now: doc.now(),
        focus_path: &scratch.focus_path,
        children: &mut scratch.children,
        ids: &mut scratch.ids,
    };
    walk.collect(
        doc.root(),
        None,
        DrawContext::ROOT,
        1.0,
        &mut scratch.entries,
    );
}

/// The topmost paint entry at a screen coordinate, scrollbar strips included.
///
/// This is the paint-order ground truth behind hit-testing: whatever entry would
/// have painted the cell last is the one the coordinate resolves to.
pub(crate) fn entry_at(doc: &Document, x: i32, y: i32) -> Option<PaintEntry> {
    paint_order(doc).into_iter().rev().find(|entry| {
        entry_contains(&entry.layout, x, y) && entry.clip.contains(i64::from(x), i64::from(y))
    })
}

/// The strip entry of one of a container's scrollbars, if that bar is shown.
///
/// Looked up fresh from paint order so a drag always works against the strip
/// geometry the user currently sees, even across relayouts.
pub(crate) fn scrollbar_strip_of(
    doc: &Document,
    container: NodeId,
    vertical: bool,
) -> Option<PaintEntry> {
    paint_order(doc).into_iter().find(|entry| {
        entry.id == container && entry.scrollbar.is_some_and(|bar| bar.vertical == vertical)
    })
}

pub(crate) fn entry_contains(layout: &LayoutRect, x: i32, y: i32) -> bool {
    let right = layout.x.saturating_add(i32::from(layout.width));
    let bottom = layout.y.saturating_add(i32::from(layout.height));

    x >= layout.x && x < right && y >= layout.y && y < bottom
}

/// Fill `path` with the focused node and its ancestors, for `ScrollbarShow::WhenFocused`.
fn fill_focused_path(doc: &Document, path: &mut NodeSet) {
    path.clear();
    let Some(focused) = doc.focused() else {
        return;
    };
    path.insert(focused);
    let mut node = focused;
    while let Some(parent) = doc.get_parent(node) {
        path.insert(parent);
        node = parent;
    }
}

/// The paint-order walk: the tree in paint order, culled to what can reach a cell.
struct Walk<'a> {
    doc: &'a Document,
    /// One instant for the whole walk, so every Frames node shows the frame of the same moment.
    now: Instant,
    focus_path: &'a NodeSet,
    children: &'a mut Vec<ChildSlot>,
    ids: &'a mut Vec<NodeId>,
}

impl Walk<'_> {
    /// `resolved` is this node's already-resolved style when the caller has one.
    ///
    /// The parent resolves each child to read its `z_index` for the sort, so the
    /// value is in hand by the time the child is walked — resolving it a second time
    /// here would double the resolve count for the whole tree, and style resolution
    /// is the largest single cost in this walk.
    fn collect(
        &mut self,
        node_id: NodeId,
        resolved: Option<Arc<ResolvedStyle>>,
        context: DrawContext,
        ancestor_opacity: f64,
        entries: &mut Vec<PaintEntry>,
    ) {
        let doc = self.doc;
        let Some(resolved) = resolved.or_else(|| doc.resolved_style_arc(node_id).ok()) else {
            return;
        };
        let opacity = ancestor_opacity * resolved.opacity;
        if resolved.display == Display::None || opacity <= 0.0 {
            return;
        }
        let Some(rect) = doc.layout_rect(node_id) else {
            return;
        };
        let layout = context.place(rect);
        let clip = context.clip;

        // Children paint in this node's context, computed in translated space, since the node
        // itself may sit inside another scroller.
        let child_context = context.children_of(layout, &resolved, || doc.scroll_offset(node_id));

        // Culling: a node whose rect lies entirely outside its clip paints nothing, so it is
        // dropped from the entries — still in the DOM, never painted and never hit. Its
        // children are visited as long as something of them could show: a non-clipping node's
        // child may overflow into view, but once the child clip is empty nothing in the
        // subtree can paint a cell. The kind is read only past this point, since a text
        // node's costs a copy of its content.
        let culled = clip.excludes(layout.x, layout.y, layout.width, layout.height);
        let mut painted = None;
        if !culled && let Some(kind) = doc.kind_view(node_id, self.now) {
            painted = Some(entries.len());
            let scroll = match kind {
                NodeKindView::Input { .. } => doc.scroll_offset(node_id),
                _ => ScrollOffset::default(),
            };
            entries.push(PaintEntry {
                id: node_id,
                kind,
                layout,
                resolved: resolved.clone(),
                opacity,
                clip,
                scrollbar: None,
                scroll,
            });
        }

        if !child_context.clip.is_empty() {
            doc.children_into(node_id, self.ids);
            let start = self.children.len();
            for (sequence, &child) in self.ids.iter().enumerate() {
                if let Ok(resolved) = doc.resolved_style_arc(child) {
                    self.children
                        .push((resolved.z_index, sequence, child, resolved));
                }
            }
            // Unstable is safe since no two children share a sequence, and it sorts in place.
            self.children[start..]
                .sort_unstable_by_key(|(z_index, sequence, _, _)| (*z_index, *sequence));

            let end = self.children.len();
            for index in start..end {
                let (_, _, child, resolved) = self.children[index].clone();
                self.collect(child, Some(resolved), child_context, opacity, entries);
            }
            self.children.truncate(start);
        }

        if let Some(index) = painted {
            let entry = entries[index].clone();
            let viewport = layout.padding_box(&resolved);
            push_scrollbars(doc, &entry, viewport, self.focus_path, entries);
        }
    }
}

/// Push the scrollbar strips a scroll container shows, if any.
fn push_scrollbars(
    doc: &Document,
    entry: &PaintEntry,
    viewport: LayoutRect,
    focus_path: &NodeSet,
    strips: &mut Vec<PaintEntry>,
) {
    let scrolls_x = entry.resolved.overflow_x == Overflow::Scroll;
    let scrolls_y = entry.resolved.overflow_y == Overflow::Scroll;
    if !scrolls_x && !scrolls_y {
        return;
    }
    let shown = match entry.resolved.scrollbar_show {
        ScrollbarShow::Always => Some(1.0),
        ScrollbarShow::WhenFocused => focus_path.contains(&entry.id).then_some(1.0),
        ScrollbarShow::WhenScrolling => when_scrolling_alpha(doc, entry),
        ScrollbarShow::Never => None,
    };
    let Some(alpha) = shown else {
        return;
    };
    if viewport.width == 0 || viewport.height == 0 {
        return;
    }

    let (max_x, max_y) = {
        let snapshot = lock::rw_read(&doc.inner.layout_snapshot);
        match snapshot.get(&entry.id) {
            Some(layout) => (layout.max_scroll_x, layout.max_scroll_y),
            None => (0, 0),
        }
    };
    let offset = doc.scroll_offset(entry.id);
    let vertical_bar = scrolls_y && max_y > 0;
    let horizontal_bar = scrolls_x && max_x > 0;

    if vertical_bar {
        let span = viewport.height;
        let (thumb_start, thumb_len) = thumb_geometry(span, viewport.height, max_y, offset.y);
        strips.push(strip_entry(
            entry,
            LayoutRect {
                x: viewport.x + i32::from(viewport.width) - 1,
                y: viewport.y,
                width: 1,
                height: span,
            },
            ScrollbarPaint {
                vertical: true,
                thumb_start,
                thumb_len,
                alpha,
            },
        ));
    }
    if horizontal_bar {
        // The vertical bar keeps the shared corner cell, so the horizontal one stops short.
        let span = viewport.width - u16::from(vertical_bar);
        let (thumb_start, thumb_len) = thumb_geometry(span, viewport.width, max_x, offset.x);
        strips.push(strip_entry(
            entry,
            LayoutRect {
                x: viewport.x,
                y: viewport.y + i32::from(viewport.height) - 1,
                width: span,
                height: 1,
            },
            ScrollbarPaint {
                vertical: false,
                thumb_start,
                thumb_len,
                alpha,
            },
        ));
    }
}

/// The visibility of a `WhenScrolling` bar right now: opaque within the hide delay
/// after the container's last scroll activity, ramping to transparent over the fade
/// duration, absent after — and pinned opaque while the bar is grabbed, however
/// long the grip is held.
fn when_scrolling_alpha(doc: &Document, entry: &PaintEntry) -> Option<f64> {
    if *lock::mutex(&doc.inner.scrollbar_grab) == Some(entry.id) {
        return Some(1.0);
    }
    let activity = lock::mutex(&doc.inner.scroll_activity)
        .get(&entry.id)
        .copied()?;
    let elapsed = doc.now().saturating_duration_since(activity);

    let delay = entry.resolved.scrollbar_hide_delay;
    if elapsed <= delay {
        return Some(1.0);
    }
    let fade = entry.resolved.scrollbar_fade_duration;
    let fading = elapsed - delay;
    if fading >= fade {
        return None;
    }
    Some(1.0 - fading.as_secs_f64() / fade.as_secs_f64())
}

fn strip_entry(entry: &PaintEntry, layout: LayoutRect, bar: ScrollbarPaint) -> PaintEntry {
    PaintEntry {
        id: entry.id,
        kind: NodeKindView::Box,
        layout,
        resolved: Arc::clone(&entry.resolved),
        opacity: entry.opacity,
        clip: entry.clip,
        scrollbar: Some(bar),
        scroll: ScrollOffset::default(),
    }
}

/// Thumb position and length along a scrollbar strip.
///
/// The thumb's length shows how much of the content the viewport covers; its position
/// shows where the scroll offset sits in its range. Both ends are exact: offset zero
/// puts the thumb at the strip start, and the maximum offset puts its far end at the
/// strip end.
fn thumb_geometry(span: u16, viewport: u16, max_scroll: u16, offset: u16) -> (u16, u16) {
    let content = u32::from(viewport) + u32::from(max_scroll);
    if span == 0 || content == 0 {
        return (0, span);
    }

    let len = rounded_div(u32::from(span) * u32::from(viewport), content).clamp(1, u32::from(span))
        as u16;
    let range = u32::from(span - len);
    let start = if max_scroll == 0 {
        0
    } else {
        rounded_div(u32::from(offset) * range, u32::from(max_scroll)) as u16
    };
    (start, len)
}

/// The scroll offset that puts the thumb at `thumb_start` — the inverse of
/// [`thumb_geometry`].
///
/// Both ends are exact in both directions: thumb at the strip start means offset
/// zero, thumb at the end of its range means the maximum offset. Between them the
/// two mappings agree up to rounding, which is what makes a grabbed thumb track
/// the cursor without drifting.
pub(crate) fn offset_for_thumb(span: u16, viewport: u16, max_scroll: u16, thumb_start: u16) -> u16 {
    let content = u32::from(viewport) + u32::from(max_scroll);
    if span == 0 || content == 0 || max_scroll == 0 {
        return 0;
    }

    let len = rounded_div(u32::from(span) * u32::from(viewport), content).clamp(1, u32::from(span))
        as u16;
    let range = u32::from(span - len);
    if range == 0 {
        return 0;
    }
    let start = u32::from(thumb_start).min(range);
    rounded_div(start * u32::from(max_scroll), range) as u16
}

fn rounded_div(numerator: u32, denominator: u32) -> u32 {
    (numerator + denominator / 2) / denominator
}

#[cfg(test)]
mod tests {
    use super::{offset_for_thumb, thumb_geometry};

    #[test]
    fn thumb_mapping_is_exact_at_both_ends() {
        for (span, viewport, max_scroll) in [(10u16, 10u16, 40u16), (5, 8, 3), (24, 24, 100)] {
            let (start_at_zero, len) = thumb_geometry(span, viewport, max_scroll, 0);
            assert_eq!(start_at_zero, 0);
            assert_eq!(offset_for_thumb(span, viewport, max_scroll, 0), 0);

            let (start_at_max, _) = thumb_geometry(span, viewport, max_scroll, max_scroll);
            assert_eq!(start_at_max, span - len);
            assert_eq!(
                offset_for_thumb(span, viewport, max_scroll, span - len),
                max_scroll
            );
        }
    }

    #[test]
    fn offset_for_thumb_clamps_past_the_range() {
        // Thumb positions beyond the strip clamp to the maximum offset.
        assert_eq!(offset_for_thumb(10, 10, 40, u16::MAX), 40);
    }

    #[test]
    fn offset_for_thumb_is_monotonic() {
        let (span, viewport, max_scroll) = (12u16, 12u16, 30u16);
        let mut last = 0;
        for start in 0..span {
            let offset = offset_for_thumb(span, viewport, max_scroll, start);
            assert!(offset >= last);
            last = offset;
        }
    }

    #[test]
    fn thumb_round_trips_when_range_covers_the_offsets() {
        // With at least as many thumb positions as offsets, no information is lost:
        // forward then inverse returns the original offset.
        let (span, viewport, max_scroll) = (30u16, 20u16, 10u16);
        for offset in 0..=max_scroll {
            let (start, _) = thumb_geometry(span, viewport, max_scroll, offset);
            assert_eq!(offset_for_thumb(span, viewport, max_scroll, start), offset);
        }
    }

    #[test]
    fn degenerate_strips_map_to_zero() {
        assert_eq!(offset_for_thumb(0, 10, 40, 3), 0);
        assert_eq!(offset_for_thumb(10, 0, 0, 3), 0);
        // No scroll range at all: the thumb fills the strip and cannot move.
        assert_eq!(offset_for_thumb(10, 10, 0, 3), 0);
    }
}
