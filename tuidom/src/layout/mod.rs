//! Taffy-based flexbox layout.
//!
//! Maintains a persistent 1:1 mapping from DOM nodes to taffy nodes, computes
//! layout through taffy, and stores absolute screen-space layout rectangles back
//! onto DOM nodes.

mod anchor;
mod scroll_anchor;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use taffy::prelude::*;
use taffy::{TaffyResult, compute_leaf_layout};
use unicode_width::UnicodeWidthStr;

use crate::document::Document;
use crate::document::input::input_scroll_range;
use crate::error::Result;
use crate::id::{NodeId, NodeMap};
use crate::image::{ASSUMED_CELL_PIXELS, intrinsic_cells};
use crate::lock;
use crate::node::{LayoutRect, NodeKind, NodeLayout, ScrollOffset};
#[cfg(test)]
use crate::performance::Allocations;
use crate::performance::count_allocations;
use crate::style::resolution::ResolvedStyle;
use crate::text::{is_break_space, lines, rows};
use anchor::Anchoring;
use scroll_anchor::ScrollAnchor;
// `Position` shadows `taffy::prelude::Position`; taffy's own positioning types are
// referenced through `taffy::style::` below.
use crate::style::{
    AlignContent, AlignItems, Border, Display, EdgeInsets, FlexDirection, FlexGap, FlexWrap,
    JustifyContent, Length, Overflow, Position, TextWrap,
};

// ---------------------------------------------------------------------------
// Persistent layout engine
// ---------------------------------------------------------------------------

/// Document-owned persistent layout engine.
///
/// The `Result`s taffy hands back are dropped, through [`taffy_ok`]: in taffy 0.16 only its
/// child-index methods, which the engine does not call, return `Err`. An id it does not hold
/// panics instead, so `mapping` must stay the only source of taffy ids.
pub(crate) struct LayoutEngine {
    taffy: TaffyTree<MeasureContext>,
    mapping: HashMap<NodeId, taffy::prelude::NodeId>,
    reverse_mapping: HashMap<taffy::prelude::NodeId, NodeId>,
    /// Whether a layout input has changed since the last successful compute.
    ///
    /// Every layout input reaches the engine through one of this type's mutating
    /// methods, so marking there covers every DOM path by construction: a path
    /// that failed to mark would be one that failed to tell the engine, and would
    /// already be broken. Marking is deliberately unconditional rather than
    /// compared against the previous value — a spurious mark costs one
    /// redundant pass, a missed one renders a stale frame.
    dirty: bool,
    /// Screen size at the last compute. It arrives as a `compute` argument
    /// rather than a mutation, so it is the one input `dirty` cannot see.
    last_dimensions: Option<(u16, u16)>,
    /// Whether the published snapshot placed any anchored node.
    has_anchored: bool,
    /// One cell's size in pixels, which images are measured by.
    cell_pixels: (u16, u16),
    /// What taffy allocated during the last compute. Taffy builds its flexbox working vectors
    /// fresh on every pass, so tests use this to separate its share of a relayout's
    /// allocations from the engine's own.
    #[cfg(test)]
    taffy_allocations: Option<Allocations>,
}

// Taffy stores compact length values in tagged raw pointers, which prevents
// automatic `Send` derivation. This is a known upstream issue; see:
// - https://github.com/DioxusLabs/taffy/issues/823
// - https://github.com/DioxusLabs/taffy/pull/855
// The layout engine is only accessed behind `DocumentInner::layout`'s mutex,
// and tuidom only constructs taffy styles from plain numeric/default values,
// so moving the engine between threads is safe.
unsafe impl Send for LayoutEngine {}

fn taffy_ok<T>(result: TaffyResult<T>) -> Option<T> {
    result
        .map_err(|err| tracing::error!("taffy returned an error: {err}"))
        .ok()
}

impl LayoutEngine {
    /// Create an empty layout engine.
    pub fn new() -> Self {
        let mut taffy = TaffyTree::new();
        // Taffy's rounding pass follows lists of absolute children it keeps on hidden and childless
        // nodes after those children are removed, and panics. See `round_to_cells`.
        taffy.disable_rounding();

        Self {
            taffy,
            mapping: HashMap::new(),
            reverse_mapping: HashMap::new(),
            // Nothing has been computed yet, so the first pass must run.
            dirty: true,
            last_dimensions: None,
            has_anchored: false,
            cell_pixels: ASSUMED_CELL_PIXELS,
            #[cfg(test)]
            taffy_allocations: None,
        }
    }

    /// What taffy allocated during the last compute.
    #[cfg(test)]
    pub(crate) fn taffy_allocations(&self) -> Option<Allocations> {
        self.taffy_allocations
    }

    /// Whether a layout pass would produce anything the snapshot does not
    /// already hold.
    ///
    /// A clean engine at unchanged dimensions recomputes a bit-identical
    /// snapshot, so the caller can keep the one it has.
    pub fn needs_compute(&self, screen_width: u16, screen_height: u16) -> bool {
        self.dirty || self.last_dimensions != Some((screen_width, screen_height))
    }

    /// Note that a scroll offset changed. An anchored node is placed from the scroll offsets
    /// above it and above its anchor, so while one exists a scroll needs a layout pass.
    pub fn scrolled(&mut self) {
        if self.has_anchored {
            self.dirty = true;
        }
    }

    /// Change the cell size images are measured by. Taffy caches measurements, so every image
    /// leaf is marked for remeasuring.
    pub fn set_cell_pixels(&mut self, cell: (u16, u16)) {
        if self.cell_pixels == cell {
            return;
        }
        self.cell_pixels = cell;
        let images: Vec<_> = self
            .mapping
            .values()
            .copied()
            .filter(|&id| {
                matches!(
                    self.taffy.get_node_context(id),
                    Some(MeasureContext::Image { .. })
                )
            })
            .collect();
        for id in images {
            self.dirty = true;
            taffy_ok(self.taffy.mark_dirty(id));
        }
    }

    /// The screen size the published snapshot was computed for.
    pub fn screen_size(&self) -> Option<(u16, u16)> {
        self.last_dimensions
    }

    /// Insert the persistent taffy node for a newly allocated DOM node.
    pub fn insert_node(&mut self, node_id: NodeId, kind: &NodeKind, resolved: &ResolvedStyle) {
        if self.mapping.contains_key(&node_id) {
            self.update_node(node_id, kind, resolved);
            return;
        }

        self.dirty = true;
        let style = to_taffy_style(resolved);
        let created = match measure_context_for(kind, resolved) {
            Some(context) => self.taffy.new_leaf_with_context(style, context),
            None => self.taffy.new_leaf(style),
        };

        if let Some(taffy_id) = taffy_ok(created) {
            self.mapping.insert(node_id, taffy_id);
            self.reverse_mapping.insert(taffy_id, node_id);
        }
    }

    /// Remove a DOM node's persistent taffy node.
    pub fn remove_node(&mut self, node_id: NodeId) {
        let Some(taffy_id) = self.mapping.remove(&node_id) else {
            return;
        };
        self.dirty = true;
        self.reverse_mapping.remove(&taffy_id);
        taffy_ok(self.taffy.remove(taffy_id));
    }

    /// Update style and measurement context for an existing node.
    pub fn update_node(&mut self, node_id: NodeId, kind: &NodeKind, resolved: &ResolvedStyle) {
        self.set_style(node_id, resolved);
        self.set_measure_context(node_id, kind, resolved);
    }

    /// Update a node's taffy style. A node without a mapping is skipped: another thread may
    /// have removed it since the tree lock was released.
    pub fn set_style(&mut self, node_id: NodeId, resolved: &ResolvedStyle) {
        let Some(&taffy_id) = self.mapping.get(&node_id) else {
            return;
        };

        self.dirty = true;
        // Wrapping is style, but measurement reads it from the context, which only a content
        // change rebuilds.
        if let Some(MeasureContext::Text {
            wrap, single_line, ..
        }) = self.taffy.get_node_context_mut(taffy_id)
        {
            *wrap = !*single_line && wraps(resolved);
        }
        taffy_ok(self.taffy.set_style(taffy_id, to_taffy_style(resolved)));
    }

    /// Update a node's taffy measurement context from DOM data, skipping a node without a
    /// mapping as [`set_style`](Self::set_style) does.
    pub fn set_measure_context(
        &mut self,
        node_id: NodeId,
        kind: &NodeKind,
        resolved: &ResolvedStyle,
    ) {
        let Some(&taffy_id) = self.mapping.get(&node_id) else {
            return;
        };

        self.dirty = true;
        let context = measure_context_for(kind, resolved);
        taffy_ok(self.taffy.set_node_context(taffy_id, context));
    }

    /// Replace a parent's taffy child list with the DOM child order, skipping nodes without a
    /// mapping as [`set_style`](Self::set_style) does.
    pub fn sync_children(&mut self, parent: NodeId, children: &[NodeId]) {
        let Some(&parent_taffy) = self.mapping.get(&parent) else {
            return;
        };

        let taffy_children: Vec<_> = children
            .iter()
            .filter_map(|child| self.mapping.get(child).copied())
            .collect();

        self.dirty = true;
        taffy_ok(self.taffy.set_children(parent_taffy, &taffy_children));
    }

    fn compute(
        &mut self,
        root: NodeId,
        tree: &VisibleTree,
        (screen_width, screen_height): (u16, u16),
        layouts: &mut Vec<(NodeId, NodeLayout)>,
    ) {
        let available = Size {
            width: AvailableSpace::Definite(screen_width as f32),
            height: AvailableSpace::Definite(screen_height as f32),
        };

        let cell = self.cell_pixels;
        // Counted for the tests alone; outside them the count costs an atomic load, and two
        // thread-local reads when the counting allocator is installed.
        let mut taffy_allocations = None;
        // A root without a mapping is logged by the collection below.
        if let Some(&taffy_root) = self.mapping.get(&root) {
            count_allocations(&mut taffy_allocations, || {
                taffy_ok(self.taffy.compute_layout_with_measure(
                    taffy_root,
                    available,
                    // The `calc` resolver is never called: no tuidom length becomes a `calc()`.
                    |inputs, _, context, style| {
                        compute_leaf_layout(
                            inputs,
                            style,
                            |_, _| 0.0,
                            |known, available| measure_fn(known, available, context, style, cell),
                        )
                    },
                ));
            });
        }
        #[cfg(test)]
        {
            self.taffy_allocations = taffy_allocations;
        }

        self.collect_absolute_layouts(root, tree, 0.0, 0.0, layouts);

        self.dirty = false;
        self.last_dimensions = Some((screen_width, screen_height));
    }

    fn collect_absolute_layouts(
        &self,
        node_id: NodeId,
        tree: &VisibleTree,
        parent_x: f32,
        parent_y: f32,
        out: &mut Vec<(NodeId, NodeLayout)>,
    ) {
        let Some(&taffy_id) = self.mapping.get(&node_id) else {
            tracing::error!(
                ?node_id,
                "node has no layout mapping, so it and its subtree are not laid out"
            );
            return;
        };
        let layout = self.taffy.unrounded_layout(taffy_id);
        let absolute_x = parent_x + layout.location.x;
        let absolute_y = parent_y + layout.location.y;
        let layout = round_to_cells(layout, absolute_x, absolute_y);
        // How far content extends beyond the box, from the same taffy pass as the rect.
        // Published unconditionally — whether an axis is *scrollable* is the overflow
        // style's call, made where offsets are clamped.
        let context = self.taffy.get_node_context(taffy_id);
        let scrolls_itself = matches!(context, Some(MeasureContext::Text { input: true, .. }));
        let (max_scroll_x, max_scroll_y) = match context {
            // taffy measures a leaf within its own box, so an Input's overhang comes from
            // its rows instead.
            Some(MeasureContext::Text {
                content,
                wrap,
                single_line,
                input: true,
            }) => {
                let content_box = |size: f32, insets: [f32; 4]| {
                    rounded_taffy_size_to_u16(size - insets.iter().sum::<f32>())
                };
                let width = content_box(
                    layout.size.width,
                    [
                        layout.padding.left,
                        layout.padding.right,
                        layout.border.left,
                        layout.border.right,
                    ],
                );
                let height = content_box(
                    layout.size.height,
                    [
                        layout.padding.top,
                        layout.padding.bottom,
                        layout.border.top,
                        layout.border.bottom,
                    ],
                );
                input_scroll_range(content, *single_line, wrap.then_some(width), width, height)
            }
            _ => (
                rounded_taffy_size_to_u16(layout.scroll_width()),
                rounded_taffy_size_to_u16(layout.scroll_height()),
            ),
        };
        out.push((
            node_id,
            NodeLayout {
                rect: LayoutRect {
                    x: rounded_taffy_position_to_i32(layout.location.x),
                    y: rounded_taffy_position_to_i32(layout.location.y),
                    width: rounded_taffy_size_to_u16(layout.size.width),
                    height: rounded_taffy_size_to_u16(layout.size.height),
                },
                max_scroll_x,
                max_scroll_y,
                scrolls_itself,
            },
        ));

        for &child in tree.children(node_id) {
            self.collect_absolute_layouts(child, tree, absolute_x, absolute_y, out);
        }
    }

    #[cfg(test)]
    pub fn mapped_node_count(&self) -> usize {
        self.mapping.len()
    }

    #[cfg(test)]
    pub fn mapping_snapshot(&self) -> Vec<(NodeId, taffy::prelude::NodeId)> {
        let mut entries = self
            .mapping
            .iter()
            .map(|(dom, taffy)| (*dom, *taffy))
            .collect::<Vec<_>>();
        entries.sort_by_key(|(dom, _)| dom.index);
        entries
    }

    #[cfg(test)]
    pub fn dom_children(&self, parent: NodeId) -> Vec<NodeId> {
        let Some(&parent_taffy) = self.mapping.get(&parent) else {
            return Vec::new();
        };
        let Ok(children) = self.taffy.children(parent_taffy) else {
            return Vec::new();
        };
        children
            .into_iter()
            .filter_map(|child| self.reverse_mapping.get(&child).copied())
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Measure context
// ---------------------------------------------------------------------------

/// Context attached to taffy leaf nodes for text measurement.
#[derive(Clone, Debug)]
enum MeasureContext {
    /// Text or Input content, and whether it wraps at the width it is given. A single-line
    /// Input never wraps.
    Text {
        content: Arc<str>,
        wrap: bool,
        single_line: bool,
        input: bool,
    },
    /// Frame-cycling content: measured on the largest frame, so cycling never
    /// reflows the layout around it.
    Frames { frames: Arc<[String]> },
    /// A canvas: its buffer's size, in cells.
    Canvas { width: u16, height: u16 },
    /// An image's size in pixels, turned into cells by the cell size at measure time.
    Image { width: u32, height: u32 },
}

/// The measurement context a node kind carries into taffy, if any.
fn measure_context_for(kind: &NodeKind, resolved: &ResolvedStyle) -> Option<MeasureContext> {
    match kind {
        NodeKind::Text { content, .. } => Some(MeasureContext::Text {
            content: content.clone(),
            wrap: wraps(resolved),
            single_line: false,
            input: false,
        }),
        NodeKind::Input { state } => Some(MeasureContext::Text {
            content: state.display_content().into(),
            wrap: state.multiline && wraps(resolved),
            single_line: !state.multiline,
            input: true,
        }),
        NodeKind::Frames { frames, .. } => Some(MeasureContext::Frames {
            frames: frames.clone(),
        }),
        NodeKind::Canvas { buffer } => Some(MeasureContext::Canvas {
            width: buffer.width(),
            height: buffer.height(),
        }),
        NodeKind::Image { data, .. } => Some(MeasureContext::Image {
            width: data.width(),
            height: data.height(),
        }),
        NodeKind::Box => None,
    }
}

// ---------------------------------------------------------------------------
// Public layout entry point
// ---------------------------------------------------------------------------

/// Compute layout for the permanent document root using persistent taffy state.
///
/// Returns every scroll offset the relayout re-clamped, with its new value. The re-clamp is a
/// scroll the engine made on the container's behalf, so the caller reports each one as a
/// scroll event, with every lock released, since a listener may mutate the document.
pub fn compute_layout(
    doc: &Document,
    screen_width: u16,
    screen_height: u16,
) -> Result<Vec<(NodeId, ScrollOffset)>> {
    // `skipped` and `nodes` are recorded rather than passed: which one applies is not
    // known until the fast path below has been tested.
    let span = tracing::debug_span!(
        "layout",
        width = screen_width,
        height = screen_height,
        skipped = tracing::field::Empty,
        nodes = tracing::field::Empty,
    );
    let _guard = span.enter();

    // A clean engine at unchanged dimensions would rebuild a bit-identical
    // snapshot, so the whole pass is skipped — including the visible-tree walk,
    // which resolves every node, and the snapshot rebuild, which clears and
    // refills the map. Both are unconditional otherwise, and at a few thousand
    // nodes they are the single largest cost in a frame that changes nothing.
    //
    // The scroll re-clamp below is skipped with them, and safely: `scroll_to`
    // clamps against the snapshot on every call, so the re-clamp exists only to
    // catch a relayout shrinking content out from under a stored offset. No
    // relayout, nothing to catch.
    if !lock::mutex(&doc.inner.layout).needs_compute(screen_width, screen_height) {
        span.record("skipped", true);
        // With no relayout the range a request was clamped to still holds.
        lock::mutex(&doc.inner.scroll_requests).clear();
        return Ok(Vec::new());
    }
    span.record("skipped", false);

    let reclamped = {
        let _tree_guard = lock::rw_read(&doc.inner.tree_mutation);
        let root = doc.root();

        let mut scratch = lock::mutex(&doc.inner.layout_scratch);
        scratch.clear();
        let LayoutScratch {
            visible,
            tree,
            anchored,
            scrollers,
            ids,
            layouts,
        } = &mut *scratch;
        collect_visible_tree(doc, root, visible, tree, anchored, scrollers, ids)?;
        span.record("nodes", visible.len());
        let anchoring = Anchoring::collect(doc, anchored, visible)?;

        let mut engine = lock::mutex(&doc.inner.layout);
        if visible.contains(&root) {
            engine.compute(root, tree, (screen_width, screen_height), layouts);
        }

        let mut layout_snapshot = lock::rw_write(&doc.inner.layout_snapshot);
        let mut scroll_offsets = lock::mutex(&doc.inner.scroll_offsets);
        // Picked against the snapshot being replaced, which is where the anchors were drawn.
        let scroll_anchors = ScrollAnchor::pick(
            doc,
            &scrollers.anchors,
            tree,
            &scroll_offsets,
            &layout_snapshot,
            &lock::mutex(&doc.inner.scroll_requests),
        );
        layout_snapshot.clear();
        layout_snapshot.extend(layouts.drain(..));

        // A relayout can shrink content, so stored offsets are re-clamped here — otherwise a
        // stale offset would keep a container scrolled past content that no longer exists.
        // A node absent from the snapshot (hidden subtree) keeps its offset untouched.
        let at_end = followers_at_end(doc, &scrollers.followers, &scroll_offsets, &layout_snapshot);
        let held: HashMap<NodeId, u16> = scroll_anchors
            .iter()
            .filter(|anchor| !at_end.contains(&anchor.container))
            .filter_map(|anchor| Some((anchor.container, anchor.offset(&layout_snapshot)?)))
            .collect();
        let mut reclamped = Vec::new();
        for (id, offset) in scroll_offsets.iter_mut() {
            if let Some(layout) = layout_snapshot.get(id) {
                let clamped = ScrollOffset {
                    x: offset.x.min(layout.max_scroll_x),
                    y: if at_end.contains(id) {
                        layout.max_scroll_y
                    } else if let Some(&held) = held.get(id) {
                        held
                    } else {
                        offset.y.min(layout.max_scroll_y)
                    },
                };
                if clamped != *offset {
                    *offset = clamped;
                    reclamped.push((*id, clamped));
                }
            }
        }
        // A follower at offset zero has no stored offset for the loop above to move.
        for id in at_end {
            if let Some(layout) = layout_snapshot.get(&id)
                && layout.max_scroll_y > 0
                && !scroll_offsets.contains_key(&id)
            {
                let followed = ScrollOffset {
                    x: 0,
                    y: layout.max_scroll_y,
                };
                scroll_offsets.insert(id, followed);
                reclamped.push((id, followed));
            }
        }

        // A `scroll_to` clamped short since the last layout, against the range this one measured.
        // A node outside the snapshot keeps its offset, as in the re-clamp above.
        for (id, requested) in lock::mutex(&doc.inner.scroll_requests).drain() {
            let Some(layout) = layout_snapshot.get(&id) else {
                continue;
            };
            let target = ScrollOffset {
                x: requested.x.min(layout.max_scroll_x),
                y: requested.y.min(layout.max_scroll_y),
            };
            let current = scroll_offsets.get(&id).copied().unwrap_or_default();
            if target == current {
                continue;
            }
            if target == ScrollOffset::default() {
                scroll_offsets.remove(&id);
            } else {
                scroll_offsets.insert(id, target);
            }
            reclamped.retain(|(node, _)| *node != id);
            reclamped.push((id, target));
        }

        // After the re-clamp, so anchored nodes are placed with the offsets this frame draws.
        anchoring.place(
            &mut layout_snapshot,
            tree,
            &scroll_offsets,
            (screen_width, screen_height),
        );
        engine.has_anchored = !anchoring.is_empty();
        reclamped
    };
    Ok(reclamped)
}

/// The followers whose vertical offset was at the end of the range they had at their last
/// layout, recording the range each has now for the next. A follower never laid out had no
/// range, so its zero offset counts as at the end.
fn followers_at_end(
    doc: &Document,
    followers: &[NodeId],
    offsets: &NodeMap<ScrollOffset>,
    snapshot: &NodeMap<NodeLayout>,
) -> HashSet<NodeId> {
    let mut ends = lock::mutex(&doc.inner.follow_ends);
    let mut at_end = HashSet::new();
    for id in followers {
        let Some(layout) = snapshot.get(id) else {
            continue;
        };
        let offset = offsets.get(id).map_or(0, |offset| offset.y);
        if offset >= ends.get(id).copied().unwrap_or(0) {
            at_end.insert(*id);
        }
        ends.insert(*id, layout.max_scroll_y);
    }
    at_end
}

/// The collections a layout pass builds, kept between passes so a relayout reuses their
/// storage.
#[derive(Debug, Default)]
pub(crate) struct LayoutScratch {
    visible: HashSet<NodeId>,
    tree: VisibleTree,
    anchored: Vec<NodeId>,
    scrollers: Scrollers,
    ids: Vec<NodeId>,
    layouts: Vec<(NodeId, NodeLayout)>,
}

/// The vertical scroll containers whose offset a relayout may move.
#[derive(Debug, Default)]
struct Scrollers {
    /// Those with `scroll_follow_end`.
    followers: Vec<NodeId>,
    /// Those with `scroll_anchor`.
    anchors: Vec<NodeId>,
}

impl LayoutScratch {
    fn clear(&mut self) {
        self.visible.clear();
        self.tree.ranges.clear();
        self.tree.child_ids.clear();
        self.anchored.clear();
        self.scrollers.followers.clear();
        self.scrollers.anchors.clear();
        self.layouts.clear();
    }
}

/// Each visible node's visible children, held flat: one list of every child, and each node's
/// range in it.
#[derive(Debug, Default)]
pub(crate) struct VisibleTree {
    ranges: HashMap<NodeId, Range<usize>>,
    child_ids: Vec<NodeId>,
}

impl VisibleTree {
    /// The visible children of `node`, empty when it is not visible.
    pub(crate) fn children(&self, node: NodeId) -> &[NodeId] {
        self.ranges
            .get(&node)
            .and_then(|range| self.child_ids.get(range.clone()))
            .unwrap_or(&[])
    }
}

fn collect_visible_tree(
    doc: &Document,
    node_id: NodeId,
    visible: &mut HashSet<NodeId>,
    tree: &mut VisibleTree,
    anchored: &mut Vec<NodeId>,
    scrollers: &mut Scrollers,
    ids: &mut Vec<NodeId>,
) -> Result<()> {
    let resolved = doc.resolved_style_unlocked(node_id)?;
    if resolved.display == Display::None {
        return Ok(());
    }

    visible.insert(node_id);
    if matches!(
        resolved.position,
        Position::Anchored(_) | Position::Adaptive(_)
    ) {
        anchored.push(node_id);
    }
    if resolved.overflow_y == Overflow::Scroll {
        if resolved.scroll_follow_end {
            scrollers.followers.push(node_id);
        }
        if resolved.scroll_anchor {
            scrollers.anchors.push(node_id);
        }
    }

    doc.children_into_unlocked(node_id, ids);
    let start = tree.child_ids.len();
    for &child in ids.iter() {
        let resolved = doc.resolved_style_unlocked(child)?;
        if resolved.display != Display::None {
            tree.child_ids.push(child);
        }
    }
    let end = tree.child_ids.len();
    tree.ranges.insert(node_id, start..end);

    // Walked by index, since each child pushes its own children after this range.
    for index in start..end {
        let child = tree.child_ids[index];
        collect_visible_tree(doc, child, visible, tree, anchored, scrollers, ids)?;
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Measure function
// ---------------------------------------------------------------------------

/// Measure function passed to taffy for computing text node sizes.
fn measure_fn(
    known_dimensions: Size<Option<f32>>,
    available_space: Size<AvailableSpace>,
    context: Option<&mut MeasureContext>,
    style: &Style,
    cell: (u16, u16),
) -> Size<f32> {
    match context {
        Some(MeasureContext::Text {
            content,
            wrap: false,
            input,
            ..
        }) => measure_unwrapped(natural_text_size(content, *input), known_dimensions),
        Some(MeasureContext::Text {
            content,
            wrap: true,
            input,
            ..
        }) => wrapped_text_size(content, *input, known_dimensions, available_space),
        // The largest frame sizes the node, so a spinner's narrow frames never
        // reflow the content around it as they cycle.
        Some(MeasureContext::Frames { frames }) => {
            let natural = frames
                .iter()
                .map(|frame| natural_text_size(frame, false))
                .fold(Size::ZERO, |acc, size| Size {
                    width: acc.width.max(size.width),
                    height: acc.height.max(size.height),
                });
            measure_unwrapped(natural, known_dimensions)
        }
        // The buffer is what the app drew last, usually for the size it was last given, so it is
        // the preferred size but no minimum: a canvas holding a buffer drawn for a larger box can
        // still shrink and report the smaller size to be redrawn for.
        Some(MeasureContext::Canvas { width, height }) => Size {
            width: canvas_axis(
                known_dimensions.width,
                available_space.width,
                f32::from(*width),
            ),
            height: canvas_axis(
                known_dimensions.height,
                available_space.height,
                f32::from(*height),
            ),
        },
        // An axis the style leaves unset follows the aspect ratio when the style sets the other.
        // Only a style-set axis counts: a size known from stretching or shrinking would grow or
        // collapse the other axis with it.
        Some(MeasureContext::Image { width, height }) => {
            let (natural_width, natural_height) = intrinsic_cells((*width, *height), cell);
            let ratio = image_cell_ratio((*width, *height), cell);
            let set_width = known_dimensions
                .width
                .filter(|_| !style.size.width.is_auto());
            let set_height = known_dimensions
                .height
                .filter(|_| !style.size.height.is_auto());
            Size {
                width: match (set_width, set_height, ratio) {
                    (None, Some(height), Some(ratio)) => (height / ratio).round(),
                    _ => canvas_axis(known_dimensions.width, available_space.width, natural_width),
                },
                height: match (set_width, set_height, ratio) {
                    (Some(width), None, Some(ratio)) => (width * ratio).round(),
                    _ => canvas_axis(
                        known_dimensions.height,
                        available_space.height,
                        natural_height,
                    ),
                },
            }
        }
        None => Size::ZERO,
    }
}

/// Text that does not wrap measures as its lines however little room it is offered, and
/// overflows, as CSS `white-space: nowrap` does.
fn measure_unwrapped(natural: Size<f32>, known_dimensions: Size<Option<f32>>) -> Size<f32> {
    known_dimensions.unwrap_or(natural)
}

fn natural_text_size(content: &str, input: bool) -> Size<f32> {
    let width = lines(content)
        .map(|(_, line)| UnicodeWidthStr::width(line) as f32)
        .fold(0.0_f32, f32::max);
    let height = measured_lines(content, input).count() as f32;
    Size { width, height }
}

/// The lines that take a row: an Input's also include the empty line its cursor can sit on after
/// a trailing newline, or in empty text.
fn measured_lines(content: &str, input: bool) -> impl Iterator<Item = (usize, &str)> {
    let last =
        (input && (content.is_empty() || content.ends_with('\n'))).then_some((content.len(), ""));
    lines(content).chain(last)
}

/// The size of `content` wrapped at the width it is given: a known width, or the available
/// width when the text is wider. As narrow as it can get, it wraps at its widest word. It is as
/// tall as its rows however little height it is offered.
fn wrapped_text_size(
    content: &str,
    input: bool,
    known_dimensions: Size<Option<f32>>,
    available_space: Size<AvailableSpace>,
) -> Size<f32> {
    let natural = natural_text_size(content, input);
    let width = match (known_dimensions.width, available_space.width) {
        (Some(width), _) => width,
        (None, AvailableSpace::Definite(limit)) => natural.width.min(limit),
        (None, AvailableSpace::MinContent) => widest_word(content),
        (None, AvailableSpace::MaxContent) => natural.width,
    };
    let cells = width.max(0.0).min(f32::from(u16::MAX)) as u16;
    let measured = measured_lines(content, input);
    let (widest, count) = rows(measured, Some(cells)).fold((0, 0), |(widest, count), row| {
        (
            widest.max(UnicodeWidthStr::width(
                row.text.trim_end_matches(is_break_space),
            )),
            count + 1,
        )
    });
    Size {
        width: known_dimensions.width.unwrap_or(widest as f32),
        height: known_dimensions.height.unwrap_or(count as f32),
    }
}

fn widest_word(content: &str) -> f32 {
    content
        .split(is_break_space)
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or(0) as f32
}

fn wraps(resolved: &ResolvedStyle) -> bool {
    resolved.text_wrap == TextWrap::Wrap
}

fn canvas_axis(known: Option<f32>, available: AvailableSpace, natural: f32) -> f32 {
    match (known, available) {
        (Some(known), _) => known,
        (None, AvailableSpace::MinContent) => 0.0,
        (None, available) => resolve_measured_axis(None, available, natural),
    }
}

/// Rows per column of an image drawn at its own aspect ratio, or `None` for an empty one.
fn image_cell_ratio(image: (u32, u32), cell: (u16, u16)) -> Option<f32> {
    if image.0 == 0 || image.1 == 0 {
        return None;
    }
    let rows_per_column = (f64::from(image.1) * f64::from(cell.0.max(1)))
        / (f64::from(image.0) * f64::from(cell.1.max(1)));
    Some(rows_per_column as f32)
}

fn resolve_measured_axis(known: Option<f32>, available: AvailableSpace, natural: f32) -> f32 {
    if let Some(known) = known {
        return known;
    }

    match available {
        AvailableSpace::Definite(limit) => natural.min(limit),
        AvailableSpace::MinContent | AvailableSpace::MaxContent => natural,
    }
}

// ---------------------------------------------------------------------------
// Style translation
// ---------------------------------------------------------------------------

fn to_taffy_style(resolved: &ResolvedStyle) -> Style {
    Style {
        display: match resolved.display {
            Display::Flex => taffy::style::Display::Flex,
            Display::None => taffy::style::Display::None,
        },
        size: Size {
            width: to_dimension(resolved.width),
            height: to_dimension(resolved.height),
        },
        min_size: Size {
            width: to_length_auto(resolved.min_width),
            height: to_length_auto(resolved.min_height),
        },
        max_size: Size {
            width: to_length_auto(resolved.max_width),
            height: to_length_auto(resolved.max_height),
        },
        margin: to_taffy_margin(resolved.margin),
        padding: to_taffy_padding(resolved.padding),
        border: to_taffy_border(resolved.border),
        flex_direction: to_taffy_flex_direction(resolved.flex_direction),
        flex_wrap: to_taffy_flex_wrap(resolved.flex_wrap),
        flex_basis: to_dimension(resolved.flex_basis),
        flex_grow: resolved.flex_grow,
        flex_shrink: resolved.flex_shrink,
        gap: to_taffy_gap(resolved.gap),
        align_self: resolved.align_self.map(to_align_items),
        align_items: to_align_items(resolved.align_items),
        align_content: to_align_content(resolved.align_content),
        justify_content: to_justify_content(resolved.justify_content),
        position: to_taffy_position(resolved.position),
        inset: to_taffy_inset(resolved.position),
        overflow: taffy::geometry::Point {
            x: to_taffy_overflow(resolved.overflow_x),
            y: to_taffy_overflow(resolved.overflow_y),
        },
        ..Default::default()
    }
}

/// Sizing is the one thing scroll containers need from taffy: `Visible` keeps a node at
/// least large enough to contain its children, while `Scroll`/`Hidden` drop that floor to
/// zero so the container takes its styled/flex size and the content overflows it. The
/// scroll offset itself never reaches taffy — it is applied at paint time.
fn to_taffy_overflow(overflow: Overflow) -> taffy::style::Overflow {
    match overflow {
        Overflow::Visible => taffy::style::Overflow::Visible,
        Overflow::Scroll => taffy::style::Overflow::Scroll,
        Overflow::Clip => taffy::style::Overflow::Hidden,
    }
}

fn to_taffy_position(position: Position) -> taffy::style::Position {
    match position {
        Position::Flow => taffy::style::Position::Relative,
        Position::Absolute { .. } | Position::Anchored(_) | Position::Adaptive(_) => {
            taffy::style::Position::Absolute
        }
    }
}

/// Absolute offsets are measured from the parent's top-left, so only `left`/`top`
/// are set. Leaving `right`/`bottom` auto keeps the node sized by its own style
/// rather than stretched between opposing insets. An anchored node is laid out at the
/// parent's origin and moved once its anchor is placed.
fn to_taffy_inset(position: Position) -> Rect<LengthPercentageAuto> {
    let (x, y) = match position {
        Position::Flow => return Rect::auto(),
        Position::Absolute { x, y } => (x, y),
        Position::Anchored(_) | Position::Adaptive(_) => (0, 0),
    };
    Rect {
        left: LengthPercentageAuto::length(x as f32),
        top: LengthPercentageAuto::length(y as f32),
        right: LengthPercentageAuto::auto(),
        bottom: LengthPercentageAuto::auto(),
    }
}

fn to_dimension(length: Length) -> Dimension {
    match length {
        Length::Cells(n) => Dimension::length(n as f32),
        Length::Percent(p) => Dimension::percent(p as f32 / 100.0),
        Length::Auto => Dimension::auto(),
    }
}

fn to_length_auto(length: Length) -> LengthPercentageAuto {
    match length {
        Length::Cells(n) => LengthPercentageAuto::length(n as f32),
        Length::Percent(p) => LengthPercentageAuto::percent(p as f32 / 100.0),
        Length::Auto => LengthPercentageAuto::auto(),
    }
}

fn to_taffy_margin(insets: EdgeInsets) -> Rect<LengthPercentageAuto> {
    Rect {
        left: LengthPercentageAuto::length(insets.left as f32),
        right: LengthPercentageAuto::length(insets.right as f32),
        top: LengthPercentageAuto::length(insets.top as f32),
        bottom: LengthPercentageAuto::length(insets.bottom as f32),
    }
}

fn to_taffy_padding(insets: EdgeInsets) -> Rect<LengthPercentage> {
    Rect {
        left: LengthPercentage::length(insets.left as f32),
        right: LengthPercentage::length(insets.right as f32),
        top: LengthPercentage::length(insets.top as f32),
        bottom: LengthPercentage::length(insets.bottom as f32),
    }
}

/// A border occupies real cells, so layout has to know about it: taffy shrinks the content
/// box by one cell per drawn side, which is what keeps children off the frame.
fn to_taffy_border(border: Border) -> Rect<LengthPercentage> {
    let insets = border.insets();
    Rect {
        left: LengthPercentage::length(insets.left as f32),
        right: LengthPercentage::length(insets.right as f32),
        top: LengthPercentage::length(insets.top as f32),
        bottom: LengthPercentage::length(insets.bottom as f32),
    }
}

fn to_taffy_flex_direction(direction: FlexDirection) -> taffy::style::FlexDirection {
    match direction {
        FlexDirection::Row => taffy::style::FlexDirection::Row,
        FlexDirection::Column => taffy::style::FlexDirection::Column,
        FlexDirection::RowReverse => taffy::style::FlexDirection::RowReverse,
        FlexDirection::ColumnReverse => taffy::style::FlexDirection::ColumnReverse,
    }
}

fn to_taffy_gap(gap: FlexGap) -> Size<LengthPercentage> {
    Size {
        width: LengthPercentage::length(gap.column as f32),
        height: LengthPercentage::length(gap.row as f32),
    }
}

fn to_taffy_flex_wrap(wrap: FlexWrap) -> taffy::style::FlexWrap {
    match wrap {
        FlexWrap::NoWrap => taffy::style::FlexWrap::NoWrap,
        FlexWrap::Wrap => taffy::style::FlexWrap::Wrap,
        FlexWrap::WrapReverse => taffy::style::FlexWrap::WrapReverse,
    }
}

fn to_align_items(a: AlignItems) -> taffy::style::AlignItems {
    match a {
        AlignItems::FlexStart => taffy::style::AlignItems::FLEX_START,
        AlignItems::FlexEnd => taffy::style::AlignItems::FLEX_END,
        AlignItems::Center => taffy::style::AlignItems::CENTER,
        AlignItems::Stretch => taffy::style::AlignItems::STRETCH,
    }
}

fn to_justify_content(j: JustifyContent) -> taffy::style::JustifyContent {
    match j {
        JustifyContent::FlexStart => taffy::style::JustifyContent::FLEX_START,
        JustifyContent::FlexEnd => taffy::style::JustifyContent::FLEX_END,
        JustifyContent::Center => taffy::style::JustifyContent::CENTER,
        JustifyContent::SpaceBetween => taffy::style::JustifyContent::SPACE_BETWEEN,
        JustifyContent::SpaceAround => taffy::style::JustifyContent::SPACE_AROUND,
    }
}

fn to_align_content(a: AlignContent) -> taffy::style::AlignContent {
    match a {
        AlignContent::FlexStart => taffy::style::AlignContent::FLEX_START,
        AlignContent::FlexEnd => taffy::style::AlignContent::FLEX_END,
        AlignContent::Center => taffy::style::AlignContent::CENTER,
        AlignContent::Stretch => taffy::style::AlignContent::STRETCH,
        AlignContent::SpaceBetween => taffy::style::AlignContent::SPACE_BETWEEN,
        AlignContent::SpaceAround => taffy::style::AlignContent::SPACE_AROUND,
    }
}

/// `layout`, whose unrounded absolute position is (`x`, `y`), moved there and with every edge
/// on a whole cell. Rounding the absolute edges rather than the sizes keeps neighbours adjacent.
fn round_to_cells(layout: &Layout, x: f32, y: f32) -> Layout {
    let length = |start: f32, length: f32| round_half_up(start + length) - round_half_up(start);
    let sides = |insets: Rect<f32>| {
        let (right, bottom) = (x + layout.size.width, y + layout.size.height);
        Rect {
            left: length(x, insets.left),
            right: -length(right, -insets.right),
            top: length(y, insets.top),
            bottom: -length(bottom, -insets.bottom),
        }
    };
    let overflow = layout.scrollable_overflow_rect.rect();
    let overflow = Rect {
        left: length(x, overflow.left),
        right: length(x, overflow.right),
        top: length(y, overflow.top),
        bottom: length(y, overflow.bottom),
    };
    Layout {
        location: taffy::geometry::Point {
            x: round_half_up(x),
            y: round_half_up(y),
        },
        size: Size {
            width: length(x, layout.size.width),
            height: length(y, layout.size.height),
        },
        border: sides(layout.border),
        padding: sides(layout.padding),
        scrollable_overflow_rect: (overflow, layout.scrollable_overflow_rect.is_reversed()).into(),
        ..*layout
    }
}

/// Halves go up on both sides of zero, so a shape rounds the same wherever it is on screen.
fn round_half_up(value: f32) -> f32 {
    (value + 0.5).floor()
}

fn rounded_taffy_position_to_i32(value: f32) -> i32 {
    if !value.is_finite() {
        return 0;
    }

    debug_assert!(
        (value - value.round()).abs() <= 0.001,
        "expected a layout value already rounded to a cell, got {value}"
    );

    value.round().clamp(i32::MIN as f32, i32::MAX as f32) as i32
}

fn rounded_taffy_size_to_u16(value: f32) -> u16 {
    if !value.is_finite() {
        return 0;
    }

    debug_assert!(
        (value - value.round()).abs() <= 0.001,
        "expected a layout value already rounded to a cell, got {value}"
    );

    value.round().clamp(0.0, u16::MAX as f32) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{
        AlignSelf, AnchorAxis, AnchorEdge, Anchored, BorderCharset, Sides, Style as DomStyle,
    };

    fn fixed_centered_style(width: u16, height: u16) -> DomStyle {
        let mut style = DomStyle::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(height));
        style.justify_content(JustifyContent::Center);
        style.align_items(AlignItems::Center);
        style
    }

    /// A 10×4 screen holding one container with two 8×4 children, so the container's
    /// content is 16 cells wide laid out as a row and 8 cells tall laid out as a column.
    fn overflowing_container(
        root_direction: FlexDirection,
        container_style: DomStyle,
    ) -> (Document, NodeId) {
        let doc = Document::new();

        let root = doc.root();
        let mut root_style = DomStyle::new();
        root_style.flex_direction(root_direction);
        doc.set_style(root, &root_style).unwrap();

        let container = doc.create_box();
        doc.set_style(container, &container_style).unwrap();
        doc.append_child(root, container).unwrap();

        for _ in 0..2 {
            let child = doc.create_box();
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(8));
            child_style.height(Length::Cells(4));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(container, child).unwrap();
        }

        compute_layout(&doc, 10, 4).unwrap();
        (doc, container)
    }

    #[test]
    fn visible_overflow_keeps_a_container_at_least_content_size() {
        let mut style = DomStyle::new();
        style.flex_direction(FlexDirection::Column);
        let (doc, container) = overflowing_container(FlexDirection::Column, style);

        let layout = doc.node(container).unwrap().layout.unwrap().rect;
        assert_eq!(layout.height, 8);
    }

    #[test]
    fn scroll_overflow_lets_a_container_shrink_below_its_content() {
        let mut style = DomStyle::new();
        style.flex_direction(FlexDirection::Column);
        style.overflow_y(Overflow::Scroll);
        let (doc, container) = overflowing_container(FlexDirection::Column, style);

        let layout = doc.node(container).unwrap().layout.unwrap().rect;
        assert_eq!(layout.height, 4);
    }

    #[test]
    fn clip_overflow_lets_a_container_shrink_below_its_content() {
        let mut style = DomStyle::new();
        style.flex_direction(FlexDirection::Column);
        style.overflow_y(Overflow::Clip);
        let (doc, container) = overflowing_container(FlexDirection::Column, style);

        let layout = doc.node(container).unwrap().layout.unwrap().rect;
        assert_eq!(layout.height, 4);
    }

    #[test]
    fn horizontal_scroll_overflow_shrinks_width() {
        let mut style = DomStyle::new();
        style.overflow_x(Overflow::Scroll);
        let (doc, container) = overflowing_container(FlexDirection::Row, style);

        let layout = doc.node(container).unwrap().layout.unwrap().rect;
        assert_eq!(layout.width, 10);
    }

    #[test]
    fn overflow_axes_are_independent() {
        // Scrollable vertically only: the horizontal axis keeps its content-size floor.
        let mut style = DomStyle::new();
        style.overflow_y(Overflow::Scroll);
        let (doc, container) = overflowing_container(FlexDirection::Row, style);

        let layout = doc.node(container).unwrap().layout.unwrap().rect;
        assert_eq!(layout.width, 16);
    }

    #[test]
    fn taffy_position_conversion_preserves_negative_values() {
        assert_eq!(rounded_taffy_position_to_i32(-3.0), -3);
        assert_eq!(rounded_taffy_size_to_u16(-3.0), 0);
    }

    /// `content` measured as a Text node, wrapping when `wrap` is set.
    fn measure_text(
        content: &str,
        wrap: bool,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) -> (f32, f32) {
        let mut context = MeasureContext::Text {
            content: content.into(),
            wrap,
            single_line: false,
            input: false,
        };
        let measured = measure_fn(
            known_dimensions,
            available_space,
            Some(&mut context),
            &Style::default(),
            (1, 2),
        );
        (measured.width, measured.height)
    }

    #[test]
    fn text_measurement_uses_known_dimensions() {
        let known = Size {
            width: Some(2.0),
            height: Some(3.0),
        };
        let available = Size {
            width: AvailableSpace::Definite(10.0),
            height: AvailableSpace::Definite(10.0),
        };
        assert_eq!(measure_text("hello", false, known, available), (2.0, 3.0));
    }

    #[test]
    fn text_offered_too_little_room_overflows_it() {
        let available = Size {
            width: AvailableSpace::Definite(5.0),
            height: AvailableSpace::Definite(1.0),
        };
        let content = "hello world\nwide line";
        assert_eq!(
            measure_text(content, false, Size::NONE, available),
            (11.0, 2.0)
        );
        assert_eq!(
            measure_text(content, true, Size::NONE, available),
            (5.0, 4.0)
        );
    }

    /// A text node in a column `width` cells wide, wrapping when `wrap` is set.
    fn text_in_column(content: &str, width: u16, wrap: bool) -> (Document, NodeId) {
        let doc = Document::new();
        let mut root_style = DomStyle::new();
        root_style.flex_direction(FlexDirection::Column);
        root_style.width(Length::Cells(width));
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(doc.root(), &root_style).unwrap();
        let text = doc.create_text(content);
        if wrap {
            let mut style = DomStyle::new();
            style.text_wrap(TextWrap::Wrap);
            doc.set_style(text, &style).unwrap();
        }
        doc.append_child(doc.root(), text).unwrap();
        compute_layout(&doc, width, 10).unwrap();
        (doc, text)
    }

    fn size_of(doc: &Document, node: NodeId) -> (u16, u16) {
        let rect = doc.node(node).unwrap().layout.unwrap().rect;
        (rect.width, rect.height)
    }

    #[test]
    fn wrapping_text_takes_a_row_per_wrapped_line_at_its_width() {
        let (doc, text) = text_in_column("the quick brown fox", 10, true);
        assert_eq!(size_of(&doc, text), (9, 2));

        let (doc, text) = text_in_column("the quick brown fox", 10, false);
        assert_eq!(size_of(&doc, text), (19, 1));

        let (doc, text) = text_in_column("short", 10, true);
        assert_eq!(size_of(&doc, text), (5, 1));
    }

    #[test]
    fn turning_wrapping_on_or_off_relays_the_text_out() {
        let (doc, text) = text_in_column("the quick brown fox", 10, false);
        let mut style = DomStyle::new();
        style.text_wrap(TextWrap::Wrap);
        doc.set_style(text, &style).unwrap();
        compute_layout(&doc, 10, 10).unwrap();
        assert_eq!(size_of(&doc, text), (9, 2));

        doc.set_style(text, &DomStyle::new()).unwrap();
        compute_layout(&doc, 10, 10).unwrap();
        assert_eq!(size_of(&doc, text), (19, 1));
    }

    #[test]
    fn wrapping_text_follows_a_width_set_on_it() {
        let (doc, text) = text_in_column("the quick brown fox", 20, true);
        let mut style = DomStyle::new();
        style.text_wrap(TextWrap::Wrap);
        style.width(Length::Cells(5));
        doc.set_style(text, &style).unwrap();
        compute_layout(&doc, 20, 10).unwrap();
        assert_eq!(size_of(&doc, text), (5, 4));
    }

    #[test]
    fn wrapping_text_at_its_narrowest_wraps_at_its_widest_word() {
        let measured = wrapped_text_size(
            "a quick fox",
            false,
            Size {
                width: None,
                height: None,
            },
            Size {
                width: AvailableSpace::MinContent,
                height: AvailableSpace::MaxContent,
            },
        );
        assert_eq!((measured.width, measured.height), (5.0, 3.0));
    }

    #[test]
    fn a_no_break_space_is_part_of_the_widest_word() {
        let measured = wrapped_text_size(
            "a\u{a0}b c",
            false,
            Size {
                width: None,
                height: None,
            },
            Size {
                width: AvailableSpace::MinContent,
                height: AvailableSpace::MaxContent,
            },
        );
        assert_eq!((measured.width, measured.height), (3.0, 2.0));
    }

    #[test]
    fn text_ending_in_a_no_break_space_takes_one_row_at_its_content_width() {
        let (doc, text) = text_in_column("ab\u{a0}", 10, true);
        assert_eq!(size_of(&doc, text), (3, 1));
    }

    #[test]
    fn a_multiline_input_wraps_and_a_single_line_one_does_not() {
        for multiline in [true, false] {
            let doc = Document::new();
            let mut root_style = DomStyle::new();
            root_style.flex_direction(FlexDirection::Column);
            root_style.width(Length::Cells(10));
            root_style.align_items(AlignItems::FlexStart);
            doc.set_style(doc.root(), &root_style).unwrap();
            let input = doc.create_input("the quick brown fox");
            doc.set_input_multiline(input, multiline).unwrap();
            let mut style = DomStyle::new();
            style.text_wrap(TextWrap::Wrap);
            doc.set_style(input, &style).unwrap();
            doc.append_child(doc.root(), input).unwrap();
            compute_layout(&doc, 10, 10).unwrap();
            let rows = if multiline { 2 } else { 1 };
            assert_eq!(size_of(&doc, input).1, rows, "multiline {multiline}");
        }
    }

    #[test]
    fn a_multiline_input_counts_the_line_after_a_trailing_newline() {
        for (value, rows) in [("a", 1), ("a\n", 2), ("a\n\n", 3), ("", 1)] {
            for wrap in [true, false] {
                let doc = Document::new();
                let mut root_style = DomStyle::new();
                root_style.flex_direction(FlexDirection::Column);
                root_style.width(Length::Cells(10));
                root_style.align_items(AlignItems::FlexStart);
                doc.set_style(doc.root(), &root_style).unwrap();
                let input = doc.create_input(value);
                doc.set_input_multiline(input, true).unwrap();
                let mut style = DomStyle::new();
                if wrap {
                    style.text_wrap(TextWrap::Wrap);
                }
                doc.set_style(input, &style).unwrap();
                doc.append_child(doc.root(), input).unwrap();
                compute_layout(&doc, 10, 10).unwrap();
                assert_eq!(size_of(&doc, input).1, rows, "{value:?} wrap {wrap}");
            }
        }
    }

    #[test]
    fn fractional_sibling_widths_stay_adjacent_after_rounding() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();
        let third = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(1));
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second, third] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Percent(100.0 / 3.0));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 10, 1).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        let third_layout = doc.node(third).unwrap().layout.unwrap().rect;

        assert_eq!(first_layout.x, 0);
        assert_eq!(
            second_layout.x,
            first_layout.x + i32::from(first_layout.width)
        );
        assert_eq!(
            third_layout.x,
            second_layout.x + i32::from(second_layout.width)
        );
        assert_eq!(third_layout.x + i32::from(third_layout.width), 10);
    }

    #[test]
    fn padding_offsets_children_inside_content_box() {
        let doc = Document::new();

        let root = doc.root();
        let child = doc.create_text("A");

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(4));
        root_style.padding(EdgeInsets::new(1, 2, 0, 3));
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();
        doc.append_child(root, child).unwrap();

        compute_layout(&doc, 10, 4).unwrap();

        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!((child_layout.x, child_layout.y), (3, 1));
    }

    #[test]
    fn margin_offsets_siblings_in_flex_layout() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(1));
        doc.set_style(root, &root_style).unwrap();

        let mut first_style = DomStyle::new();
        first_style.width(Length::Cells(2));
        first_style.height(Length::Cells(1));
        first_style.margin(EdgeInsets::new(0, 1, 0, 0));
        doc.set_style(first, &first_style).unwrap();

        let mut second_style = DomStyle::new();
        second_style.width(Length::Cells(2));
        second_style.height(Length::Cells(1));
        doc.set_style(second, &second_style).unwrap();

        doc.append_child(root, first).unwrap();
        doc.append_child(root, second).unwrap();

        compute_layout(&doc, 10, 1).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.x, 0);
        assert_eq!(second_layout.x, 3);
    }

    #[test]
    fn flex_direction_column_stacks_children_vertically() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(4));
        root_style.flex_direction(FlexDirection::Column);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 10, 4).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!((first_layout.x, first_layout.y), (0, 0));
        assert_eq!((second_layout.x, second_layout.y), (0, 1));
    }

    #[test]
    fn row_flex_gap_spaces_children_horizontally() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(1));
        root_style.gap(FlexGap::new(0, 2));
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 10, 1).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.x, 0);
        assert_eq!(second_layout.x, 4);
    }

    #[test]
    fn column_flex_gap_spaces_children_vertically() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(2));
        root_style.height(Length::Cells(5));
        root_style.flex_direction(FlexDirection::Column);
        root_style.gap(FlexGap::new(2, 0));
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 2, 5).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.y, 0);
        assert_eq!(second_layout.y, 3);
    }

    #[test]
    fn flex_grow_distributes_extra_space() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(12));
        root_style.height(Length::Cells(1));
        doc.set_style(root, &root_style).unwrap();

        for (child, grow) in [(first, 1.0), (second, 2.0)] {
            let mut child_style = DomStyle::new();
            child_style.height(Length::Cells(1));
            child_style.flex_basis(Length::Cells(0));
            child_style.flex_grow(grow);
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 12, 1).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.width, 4);
        assert_eq!(second_layout.width, 8);
        assert_eq!(second_layout.x, 4);
    }

    #[test]
    fn flex_shrink_distributes_overflow() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(8));
        root_style.height(Length::Cells(1));
        doc.set_style(root, &root_style).unwrap();

        for (child, shrink) in [(first, 1.0), (second, 3.0)] {
            let mut child_style = DomStyle::new();
            child_style.height(Length::Cells(1));
            child_style.flex_basis(Length::Cells(6));
            child_style.flex_shrink(shrink);
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 8, 1).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.width, 5);
        assert_eq!(second_layout.width, 3);
        assert_eq!(second_layout.x, 5);
    }

    /// Absolute insets resolve against the parent's padding box, so the parent's own
    /// padding does not push an absolute child inward. A border does, because the padding
    /// box starts inside it — see
    /// `absolute_child_of_a_bordered_parent_lands_inside_the_frame`. This parent has no
    /// border, so its padding box origin coincides with its box origin.
    #[test]
    fn absolute_offset_resolves_against_parent_origin_ignoring_parent_padding() {
        let doc = Document::new();

        let root = doc.root();
        let parent = doc.create_box();
        let flush = doc.create_box();
        let offset = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(20));
        root_style.height(Length::Cells(10));
        root_style.padding(EdgeInsets::all(4));
        doc.set_style(root, &root_style).unwrap();

        let mut parent_style = DomStyle::new();
        parent_style.width(Length::Cells(10));
        parent_style.height(Length::Cells(5));
        parent_style.padding(EdgeInsets::new(3, 0, 0, 2));
        doc.set_style(parent, &parent_style).unwrap();
        doc.append_child(root, parent).unwrap();

        for (child, position) in [
            (flush, Position::Absolute { x: 0, y: 0 }),
            (offset, Position::Absolute { x: 3, y: 1 }),
        ] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(1));
            child_style.height(Length::Cells(1));
            child_style.position(position);
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(parent, child).unwrap();
        }

        compute_layout(&doc, 20, 10).unwrap();

        // The parent sits at the root's padding origin, and published rects are screen-absolute.
        let parent_layout = doc.node(parent).unwrap().layout.unwrap().rect;
        assert_eq!((parent_layout.x, parent_layout.y), (4, 4));

        let flush_layout = doc.node(flush).unwrap().layout.unwrap().rect;
        assert_eq!((flush_layout.x, flush_layout.y), (4, 4));

        let offset_layout = doc.node(offset).unwrap().layout.unwrap().rect;
        assert_eq!((offset_layout.x, offset_layout.y), (7, 5));
    }

    #[test]
    fn border_insets_children_by_one_cell_per_drawn_side() {
        let doc = Document::new();

        let parent = doc.create_box();
        let child = doc.create_box();

        let mut parent_style = DomStyle::new();
        parent_style.width(Length::Cells(10));
        parent_style.height(Length::Cells(6));
        parent_style.border(Border::new(BorderCharset::single()));
        doc.set_style(parent, &parent_style).unwrap();
        doc.append_child(doc.root(), parent).unwrap();

        let mut child_style = DomStyle::new();
        child_style.flex_grow(1.0);
        child_style.align_self(AlignSelf::Stretch);
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(parent, child).unwrap();

        compute_layout(&doc, 20, 10).unwrap();

        // The parent keeps its full border-box rect; the frame comes out of the child.
        let parent_layout = doc.node(parent).unwrap().layout.unwrap().rect;
        assert_eq!(
            (
                parent_layout.x,
                parent_layout.y,
                parent_layout.width,
                parent_layout.height
            ),
            (0, 0, 10, 6)
        );

        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!(
            (
                child_layout.x,
                child_layout.y,
                child_layout.width,
                child_layout.height
            ),
            (1, 1, 8, 4)
        );
    }

    #[test]
    fn a_border_on_one_side_only_insets_that_side() {
        let doc = Document::new();

        let parent = doc.create_box();
        let child = doc.create_box();

        let mut parent_style = DomStyle::new();
        parent_style.width(Length::Cells(10));
        parent_style.height(Length::Cells(6));
        parent_style.border(
            Border::new(BorderCharset::single()).with_sides(Sides::new(false, false, false, true)),
        );
        doc.set_style(parent, &parent_style).unwrap();
        doc.append_child(doc.root(), parent).unwrap();

        let mut child_style = DomStyle::new();
        child_style.flex_grow(1.0);
        child_style.align_self(AlignSelf::Stretch);
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(parent, child).unwrap();

        compute_layout(&doc, 20, 10).unwrap();

        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!(
            (
                child_layout.x,
                child_layout.y,
                child_layout.width,
                child_layout.height
            ),
            (1, 0, 9, 6)
        );
    }

    /// The counterpart to `absolute_offset_resolves_against_parent_origin_ignoring_parent_padding`:
    /// absolute insets resolve against the padding box, which a border — unlike padding —
    /// moves. `Absolute { x: 0, y: 0 }` therefore lands just inside the frame instead of on
    /// top of it, which is what stops an absolute child from painting over its parent's border.
    #[test]
    fn absolute_child_of_a_bordered_parent_lands_inside_the_frame() {
        let doc = Document::new();

        let parent = doc.create_box();
        let flush = doc.create_box();

        let mut parent_style = DomStyle::new();
        parent_style.width(Length::Cells(10));
        parent_style.height(Length::Cells(6));
        parent_style.padding(EdgeInsets::all(2));
        parent_style.border(Border::new(BorderCharset::single()));
        doc.set_style(parent, &parent_style).unwrap();
        doc.append_child(doc.root(), parent).unwrap();

        let mut flush_style = DomStyle::new();
        flush_style.width(Length::Cells(1));
        flush_style.height(Length::Cells(1));
        flush_style.position(Position::Absolute { x: 0, y: 0 });
        doc.set_style(flush, &flush_style).unwrap();
        doc.append_child(parent, flush).unwrap();

        compute_layout(&doc, 20, 10).unwrap();

        // Inset by the border, but not by the parent's padding.
        let flush_layout = doc.node(flush).unwrap().layout.unwrap().rect;
        assert_eq!((flush_layout.x, flush_layout.y), (1, 1));
    }

    #[test]
    fn absolute_node_is_removed_from_sibling_flow() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let absolute = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(2));
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, absolute, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            if child == absolute {
                child_style.position(Position::Absolute { x: 7, y: 1 });
            }
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 10, 2).unwrap();

        // `second` takes the slot the absolute node would have occupied in flow.
        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!((first_layout.x, first_layout.y), (0, 0));
        assert_eq!((second_layout.x, second_layout.y), (2, 0));

        let absolute_layout = doc.node(absolute).unwrap().layout.unwrap().rect;
        assert_eq!((absolute_layout.x, absolute_layout.y), (7, 1));
    }

    #[test]
    fn children_of_absolute_node_lay_out_relative_to_it() {
        let doc = Document::new();

        let root = doc.root();
        let absolute = doc.create_box();
        let child = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(20));
        root_style.height(Length::Cells(10));
        doc.set_style(root, &root_style).unwrap();

        let mut absolute_style = DomStyle::new();
        absolute_style.width(Length::Cells(8));
        absolute_style.height(Length::Cells(4));
        absolute_style.padding(EdgeInsets::all(1));
        absolute_style.position(Position::Absolute { x: 5, y: 2 });
        doc.set_style(absolute, &absolute_style).unwrap();
        doc.append_child(root, absolute).unwrap();

        let mut child_style = DomStyle::new();
        child_style.width(Length::Cells(2));
        child_style.height(Length::Cells(1));
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(absolute, child).unwrap();

        compute_layout(&doc, 20, 10).unwrap();

        // Flow child of an absolute node still honors that node's padding.
        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!((child_layout.x, child_layout.y), (6, 3));
    }

    #[test]
    fn absolute_node_may_overflow_parent_bounds_with_negative_offsets() {
        let doc = Document::new();

        let root = doc.root();
        let parent = doc.create_box();
        let child = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(20));
        root_style.height(Length::Cells(10));
        root_style.padding(EdgeInsets::all(2));
        doc.set_style(root, &root_style).unwrap();

        let mut parent_style = DomStyle::new();
        parent_style.width(Length::Cells(4));
        parent_style.height(Length::Cells(2));
        doc.set_style(parent, &parent_style).unwrap();
        doc.append_child(root, parent).unwrap();

        let mut child_style = DomStyle::new();
        child_style.width(Length::Cells(1));
        child_style.height(Length::Cells(1));
        child_style.position(Position::Absolute { x: -3, y: -3 });
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(parent, child).unwrap();

        compute_layout(&doc, 20, 10).unwrap();

        // Escapes the parent box entirely; paint clips to the screen, not to the parent.
        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!((child_layout.x, child_layout.y), (-1, -1));
    }

    #[test]
    fn absolute_node_honors_display_none() {
        let doc = Document::new();

        let root = doc.root();
        let absolute = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(5));
        doc.set_style(root, &root_style).unwrap();

        let mut absolute_style = DomStyle::new();
        absolute_style.width(Length::Cells(2));
        absolute_style.height(Length::Cells(1));
        absolute_style.position(Position::Absolute { x: 3, y: 3 });
        absolute_style.display(Display::None);
        doc.set_style(absolute, &absolute_style).unwrap();
        doc.append_child(root, absolute).unwrap();

        compute_layout(&doc, 10, 5).unwrap();

        assert!(doc.node(absolute).unwrap().layout.is_none());
    }

    #[test]
    fn row_reverse_lays_children_out_from_the_end_of_the_main_axis() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(1));
        root_style.flex_direction(FlexDirection::RowReverse);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 10, 1).unwrap();

        // First child packs against the right edge; DOM order runs right to left.
        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.x, 8);
        assert_eq!(second_layout.x, 6);
    }

    #[test]
    fn column_reverse_lays_children_out_from_the_bottom() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(4));
        root_style.height(Length::Cells(6));
        root_style.flex_direction(FlexDirection::ColumnReverse);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(2));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 4, 6).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        assert_eq!(first_layout.y, 4);
        assert_eq!(second_layout.y, 2);
    }

    #[test]
    fn wrap_reverse_stacks_lines_in_reverse_cross_axis_order() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();
        let third = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(5));
        root_style.height(Length::Cells(2));
        root_style.flex_wrap(FlexWrap::WrapReverse);
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second, third] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 5, 2).unwrap();

        // Same wrapping as `Wrap`, but the first line sits at the bottom.
        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        let third_layout = doc.node(third).unwrap().layout.unwrap().rect;
        assert_eq!((first_layout.x, first_layout.y), (0, 1));
        assert_eq!((second_layout.x, second_layout.y), (2, 1));
        assert_eq!((third_layout.x, third_layout.y), (0, 0));
    }

    #[test]
    fn flex_basis_sets_initial_main_axis_size() {
        let doc = Document::new();

        let root = doc.root();
        let child = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(1));
        doc.set_style(root, &root_style).unwrap();

        let mut child_style = DomStyle::new();
        child_style.height(Length::Cells(1));
        child_style.flex_basis(Length::Cells(4));
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(root, child).unwrap();

        compute_layout(&doc, 10, 1).unwrap();

        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!(child_layout.width, 4);
    }

    /// A screen-tall column holding a grown column, then a row, then a scroll container whose
    /// content is 50 cells tall, with `section` applied to the grown column and `row` to the row.
    fn nested_scroller(
        section: impl Fn(&mut DomStyle),
        row: impl Fn(&mut DomStyle),
    ) -> (Document, NodeId) {
        let doc = Document::new();
        let mut column = DomStyle::new();
        column.flex_direction(FlexDirection::Column);
        doc.set_style(doc.root(), &column).unwrap();

        let section_node = doc.create_box();
        let mut section_style = column.clone();
        section_style.flex_grow(1.0);
        section(&mut section_style);
        doc.set_style(section_node, &section_style).unwrap();
        doc.append_child(doc.root(), section_node).unwrap();

        let row_node = doc.create_box();
        let mut row_style = DomStyle::new();
        row(&mut row_style);
        doc.set_style(row_node, &row_style).unwrap();
        doc.append_child(section_node, row_node).unwrap();

        let scroller = doc.create_box();
        let mut scroller_style = column;
        scroller_style.overflow_y(Overflow::Scroll);
        doc.set_style(scroller, &scroller_style).unwrap();
        doc.append_child(row_node, scroller).unwrap();

        let content = doc.create_box();
        let mut content_style = DomStyle::new();
        content_style.width(Length::Cells(4));
        content_style.height(Length::Cells(50));
        doc.set_style(content, &content_style).unwrap();
        doc.append_child(scroller, content).unwrap();

        compute_layout(&doc, 10, 8).unwrap();
        (doc, scroller)
    }

    #[test]
    fn a_zero_min_height_on_every_flexible_ancestor_bounds_a_nested_scroller() {
        // The scroller drops its own floor, but each unclipped column item above it floors at
        // the scroller's content, so it ends up as tall as that content.
        let height = |(doc, scroller): (Document, NodeId)| {
            doc.node(scroller).unwrap().layout.unwrap().rect.height
        };
        let zero = |style: &mut DomStyle| style.min_height(Length::Cells(0));
        assert_eq!(height(nested_scroller(|_| {}, |_| {})), 50);
        assert_eq!(height(nested_scroller(zero, |_| {})), 50);
        assert_eq!(height(nested_scroller(|_| {}, zero)), 50);
        assert_eq!(height(nested_scroller(zero, zero)), 8);
    }

    #[test]
    fn min_width_raises_a_node_above_its_size_and_wins_over_max_width() {
        let doc = Document::new();
        let mut root_style = DomStyle::new();
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(doc.root(), &root_style).unwrap();

        let raised = doc.create_box();
        let mut raised_style = DomStyle::new();
        raised_style.width(Length::Cells(3));
        raised_style.min_width(Length::Cells(6));
        doc.set_style(raised, &raised_style).unwrap();
        doc.append_child(doc.root(), raised).unwrap();

        let clashing = doc.create_box();
        let mut clashing_style = raised_style.clone();
        clashing_style.max_width(Length::Cells(4));
        doc.set_style(clashing, &clashing_style).unwrap();
        doc.append_child(doc.root(), clashing).unwrap();

        compute_layout(&doc, 20, 1).unwrap();

        assert_eq!(doc.node(raised).unwrap().layout.unwrap().rect.width, 6);
        assert_eq!(doc.node(clashing).unwrap().layout.unwrap().rect.width, 6);
    }

    #[test]
    fn max_width_caps_a_grown_node_and_max_height_a_stretched_one() {
        let doc = Document::new();
        let child = doc.create_box();
        let mut child_style = DomStyle::new();
        child_style.flex_grow(1.0);
        child_style.max_width(Length::Cells(7));
        child_style.max_height(Length::Cells(2));
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(doc.root(), child).unwrap();

        compute_layout(&doc, 20, 5).unwrap();

        let rect = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!((rect.width, rect.height), (7, 2));
    }

    #[test]
    fn a_percent_min_resolves_against_a_definite_parent() {
        let doc = Document::new();
        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(20));
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(doc.root(), &root_style).unwrap();

        let child = doc.create_box();
        let mut child_style = DomStyle::new();
        child_style.min_width(Length::Percent(25.0));
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(doc.root(), child).unwrap();

        compute_layout(&doc, 20, 1).unwrap();

        assert_eq!(doc.node(child).unwrap().layout.unwrap().rect.width, 5);
    }

    #[test]
    fn flex_wrap_moves_overflowing_children_to_next_line() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();
        let third = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(5));
        root_style.height(Length::Cells(2));
        root_style.flex_wrap(FlexWrap::Wrap);
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second, third] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 5, 2).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        let third_layout = doc.node(third).unwrap().layout.unwrap().rect;
        assert_eq!((first_layout.x, first_layout.y), (0, 0));
        assert_eq!((second_layout.x, second_layout.y), (2, 0));
        assert_eq!((third_layout.x, third_layout.y), (0, 1));
    }

    #[test]
    fn align_content_places_wrapped_lines_in_cross_axis() {
        let doc = Document::new();

        let root = doc.root();
        let first = doc.create_box();
        let second = doc.create_box();
        let third = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(5));
        root_style.height(Length::Cells(6));
        root_style.flex_wrap(FlexWrap::Wrap);
        root_style.align_content(AlignContent::Center);
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();

        for child in [first, second, third] {
            let mut child_style = DomStyle::new();
            child_style.width(Length::Cells(2));
            child_style.height(Length::Cells(1));
            doc.set_style(child, &child_style).unwrap();
            doc.append_child(root, child).unwrap();
        }

        compute_layout(&doc, 5, 6).unwrap();

        let first_layout = doc.node(first).unwrap().layout.unwrap().rect;
        let second_layout = doc.node(second).unwrap().layout.unwrap().rect;
        let third_layout = doc.node(third).unwrap().layout.unwrap().rect;
        assert_eq!((first_layout.x, first_layout.y), (0, 2));
        assert_eq!((second_layout.x, second_layout.y), (2, 2));
        assert_eq!((third_layout.x, third_layout.y), (0, 3));
    }

    #[test]
    fn align_self_overrides_parent_cross_axis_alignment() {
        let doc = Document::new();

        let root = doc.root();
        let child = doc.create_box();

        let mut root_style = DomStyle::new();
        root_style.width(Length::Cells(10));
        root_style.height(Length::Cells(5));
        root_style.align_items(AlignItems::FlexStart);
        doc.set_style(root, &root_style).unwrap();

        let mut child_style = DomStyle::new();
        child_style.width(Length::Cells(2));
        child_style.height(Length::Cells(1));
        child_style.align_self(AlignSelf::Center);
        doc.set_style(child, &child_style).unwrap();
        doc.append_child(root, child).unwrap();

        compute_layout(&doc, 10, 5).unwrap();

        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;
        assert_eq!((child_layout.x, child_layout.y), (0, 2));
    }

    #[test]
    fn nested_layout_positions_are_stored_as_absolute_screen_coordinates() {
        let doc = Document::new();

        let root = doc.root();
        let parent = doc.create_box();
        let child = doc.create_box();

        doc.set_style(root, &fixed_centered_style(100, 40)).unwrap();
        doc.set_style(parent, &fixed_centered_style(50, 20))
            .unwrap();

        let mut child_style = DomStyle::new();
        child_style.width(Length::Cells(10));
        child_style.height(Length::Cells(5));
        doc.set_style(child, &child_style).unwrap();

        doc.append_child(root, parent).unwrap();
        doc.append_child(parent, child).unwrap();

        compute_layout(&doc, 100, 40).unwrap();

        let root_layout = doc.node(root).unwrap().layout.unwrap().rect;
        let parent_layout = doc.node(parent).unwrap().layout.unwrap().rect;
        let child_layout = doc.node(child).unwrap().layout.unwrap().rect;

        assert_eq!((root_layout.x, root_layout.y), (0, 0));
        assert_eq!((parent_layout.x, parent_layout.y), (25, 10));
        assert_eq!((child_layout.x, child_layout.y), (45, 18));
    }

    /// taffy before 0.13 floored a growing item's content size by its container's padding, so a
    /// column sized by its content came out taller by that padding, and the item grew into it.
    #[test]
    fn a_padded_column_sized_by_a_growing_child_adds_only_its_padding() {
        for ((top, bottom), frame_height) in [((1, 1), 3), ((2, 2), 5), ((0, 2), 3)] {
            let doc = Document::new();
            let mut root_style = DomStyle::new();
            root_style.flex_direction(FlexDirection::Column);
            doc.set_style(doc.root(), &root_style).unwrap();

            let frame = doc.create_box();
            let mut frame_style = DomStyle::new();
            frame_style.flex_direction(FlexDirection::Column);
            frame_style.padding(EdgeInsets::new(top, 2, bottom, 2));
            doc.set_style(frame, &frame_style).unwrap();
            doc.append_child(doc.root(), frame).unwrap();

            let area = doc.create_box();
            let mut area_style = DomStyle::new();
            area_style.min_height(Length::Cells(1));
            area_style.flex_grow(1.0);
            doc.set_style(area, &area_style).unwrap();
            doc.append_child(frame, area).unwrap();

            compute_layout(&doc, 12, 10).unwrap();
            assert_eq!(size_of(&doc, frame).1, frame_height, "({top}, {bottom})");
            assert_eq!(size_of(&doc, area).1, 1, "({top}, {bottom})");
        }
    }

    fn set_display(doc: &Document, node: NodeId, display: Display) {
        doc.update_style(node, |style| style.display(display))
            .unwrap();
    }

    fn boxed_under(doc: &Document, parent: NodeId, style: impl FnOnce(&mut DomStyle)) -> NodeId {
        let node = doc.create_box();
        let mut node_style = DomStyle::new();
        style(&mut node_style);
        doc.set_style(node, &node_style).unwrap();
        doc.append_child(parent, node).unwrap();
        node
    }

    fn floating_under(doc: &Document, parent: NodeId, x: i32, y: i32) -> NodeId {
        boxed_under(doc, parent, |style| {
            style.width(Length::Cells(2));
            style.height(Length::Cells(1));
            style.position(Position::Absolute { x, y });
        })
    }

    fn position_of(doc: &Document, node: NodeId) -> (i32, i32) {
        let rect = doc.node(node).unwrap().layout.unwrap().rect;
        (rect.x, rect.y)
    }

    #[test]
    fn removing_the_only_child_of_a_visible_box_when_it_is_absolute_lays_out() {
        let doc = Document::new();
        let panel = boxed_under(&doc, doc.root(), |_| {});
        let floating = floating_under(&doc, panel, 1, 1);
        compute_layout(&doc, 20, 10).unwrap();

        doc.remove_node(floating).unwrap();
        compute_layout(&doc, 20, 10).unwrap();
    }

    #[test]
    fn an_absolute_node_can_be_removed_from_a_hidden_box() {
        let doc = Document::new();
        let view = boxed_under(&doc, doc.root(), |_| {});
        boxed_under(&doc, view, |_| {});
        let floating = floating_under(&doc, view, 1, 1);
        compute_layout(&doc, 20, 10).unwrap();

        set_display(&doc, view, Display::None);
        doc.remove_node(floating).unwrap();
        compute_layout(&doc, 20, 10).unwrap();
    }

    #[test]
    fn an_absolute_node_can_be_removed_from_deep_in_a_hidden_box() {
        let doc = Document::new();
        let view = boxed_under(&doc, doc.root(), |_| {});
        let scroller = boxed_under(&doc, view, |style| style.overflow_y(Overflow::Scroll));
        boxed_under(&doc, scroller, |_| {});
        let floating = floating_under(&doc, scroller, 1, 1);
        compute_layout(&doc, 20, 10).unwrap();

        set_display(&doc, view, Display::None);
        compute_layout(&doc, 20, 10).unwrap();
        doc.remove_node(floating).unwrap();
        boxed_under(&doc, doc.root(), |_| {});
        compute_layout(&doc, 20, 10).unwrap();
    }

    #[test]
    fn an_absolute_node_moved_out_of_a_hidden_box_can_be_removed() {
        let doc = Document::new();
        let hidden = boxed_under(&doc, doc.root(), |_| {});
        boxed_under(&doc, hidden, |_| {});
        let shown = boxed_under(&doc, doc.root(), |_| {});
        let floating = floating_under(&doc, hidden, 5, 2);
        compute_layout(&doc, 20, 10).unwrap();

        set_display(&doc, hidden, Display::None);
        doc.append_child(shown, floating).unwrap();
        compute_layout(&doc, 20, 10).unwrap();
        assert_eq!(position_of(&doc, floating), (5, 2));

        doc.remove_node(floating).unwrap();
        compute_layout(&doc, 20, 10).unwrap();
    }

    /// Switches between two views by `display`, taking absolute, anchored and scrolled nodes out
    /// of them, in and out of sight, at every step.
    #[test]
    fn switching_views_by_display_while_their_nodes_come_and_go_lays_out() {
        let doc = Document::new();
        let views = [0, 1].map(|_| {
            let view = boxed_under(&doc, doc.root(), |_| {});
            let scroller = boxed_under(&doc, view, |style| style.overflow_y(Overflow::Scroll));
            let row = boxed_under(&doc, scroller, |style| {
                style.width(Length::Cells(4));
                style.height(Length::Cells(20));
            });
            (view, scroller, row)
        });
        set_display(&doc, views[1].0, Display::None);

        for step in 0..12 {
            let (view, scroller, row) = views[step % 2];
            let (other_view, other_scroller, _) = views[(step + 1) % 2];
            let badge = floating_under(&doc, view, 1, 1);
            let scrolled = floating_under(&doc, scroller, 2, 0);
            let tip = boxed_under(&doc, row, |style| {
                style.width(Length::Cells(2));
                style.height(Length::Cells(1));
                style.position(Position::Anchored(Anchored::new(
                    badge,
                    AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
                    AnchorAxis::new(AnchorEdge::Start, AnchorEdge::End),
                )));
            });
            compute_layout(&doc, 20, 10).unwrap();
            assert_eq!(size_of(&doc, tip), (2, 1));
            doc.scroll_to(scroller, 0, 3).unwrap();

            set_display(&doc, view, Display::None);
            set_display(&doc, other_view, Display::Flex);
            if step % 3 == 0 {
                compute_layout(&doc, 20, 10).unwrap();
            }
            doc.remove_node(badge).unwrap();
            if step % 4 < 2 {
                doc.append_child(other_scroller, scrolled).unwrap();
                compute_layout(&doc, 20, 10).unwrap();
                assert_eq!(size_of(&doc, scrolled), (2, 1));
                doc.remove_node(scrolled).unwrap();
            } else {
                doc.remove_node(scrolled).unwrap();
            }
            doc.remove_node(tip).unwrap();
            compute_layout(&doc, 20, 10).unwrap();
            assert!(doc.node(view).unwrap().layout.is_none());
        }
    }
}
