//! Node data storage and public view types.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

use crate::animation::TransitionConfig;
use crate::animation::TransitionProperty;
use crate::canvas::CanvasBuffer;
use crate::id::NodeId;
use crate::image::{ImageData, ImageFit};
use crate::spans::TextRun;
use crate::style::resolution::ResolvedStyle;
use crate::style::{BackgroundClip, EdgeInsets, Overflow, Style};

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Computed layout for a node — position and size in terminal cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutRect {
    /// X position in terminal cells. May be negative when content is offscreen.
    pub x: i32,
    /// Y position in terminal cells. May be negative when content is offscreen.
    pub y: i32,
    /// Width in terminal cells.
    pub width: u16,
    /// Height in terminal cells.
    pub height: u16,
}

/// A node's entry in the published layout snapshot: its rectangle as laid out plus how far
/// its content can scroll.
///
/// The maximum scroll is published with the rect because it comes from the same layout
/// pass — taffy measures how far content extends beyond the box — and clamping a scroll
/// offset needs both under one read.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NodeLayout {
    /// The node's rectangle as laid out, before any ancestor's scroll offset.
    pub rect: LayoutRect,
    /// Maximum horizontal scroll offset in terminal cells.
    pub max_scroll_x: u16,
    /// Maximum vertical scroll offset in terminal cells.
    pub max_scroll_y: u16,
    /// Whether the node scrolls its own content whatever its overflow, as an Input does to
    /// follow its cursor.
    pub scrolls_itself: bool,
}

impl NodeLayout {
    /// The range a scroll offset on this node clamps to: the overhang on every axis it can
    /// scroll on.
    pub(crate) fn scroll_range(&self, resolved: &ResolvedStyle) -> (u16, u16) {
        let axis = |overflow, max| {
            if self.scrolls_itself || overflow == Overflow::Scroll {
                max
            } else {
                0
            }
        };
        (
            axis(resolved.overflow_x, self.max_scroll_x),
            axis(resolved.overflow_y, self.max_scroll_y),
        )
    }
}

/// A node's computed layout as seen through [`NodeView`].
///
/// Exposes what downstream scroll and virtualization code needs from one layout pass:
/// the border-box rect, the scrollport it bounds descendants to, and how far its content
/// can actually scroll. Max scroll is zero on any axis whose overflow is not
/// [`Overflow::Scroll`](crate::style::Overflow::Scroll), except on an Input, which scrolls to
/// follow its cursor whatever its overflow. It matches what
/// [`Document::scroll_to`](crate::Document::scroll_to) clamps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayoutView {
    /// The node's border box as laid out, in screen cells. May be negative when offscreen.
    ///
    /// Scroll offsets are applied at paint time, so this is the position before any ancestor
    /// scrolls. [`Document::screen_rect`](crate::Document::screen_rect) gives where the node
    /// is drawn.
    pub rect: LayoutRect,
    /// The scrollport: the padding box a scrolling or clipping node bounds its
    /// descendants to. Equal to `rect` deflated by the border on any node.
    pub scrollport: LayoutRect,
    /// Maximum horizontal scroll offset in terminal cells.
    pub max_scroll_x: u16,
    /// Maximum vertical scroll offset in terminal cells.
    pub max_scroll_y: u16,
}

/// A scroll container's current offset in terminal cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScrollOffset {
    /// Horizontal offset: how many cells of content are scrolled off the left edge.
    pub x: u16,
    /// Vertical offset: how many cells of content are scrolled off the top edge.
    pub y: u16,
}

impl LayoutRect {
    /// The rect a node paints its own content into: the layout rect deflated by the border
    /// and then by padding.
    ///
    /// A background still fills the whole layout rect, since both are space *inside* the
    /// node. Only content the node paints itself — Text and Input glyphs, and the input
    /// cursor — is inset, which puts it where taffy already places a container's children.
    pub(crate) fn content_rect(self, resolved: &ResolvedStyle) -> Self {
        self.deflate(resolved.border.insets())
            .deflate(resolved.padding)
    }

    /// The rect a scrolling or clipping node bounds its descendants' painting to: the
    /// layout rect deflated by the border. Padding stays inside the viewport — scrolled
    /// content slides through the padding, but never over the frame.
    pub(crate) fn padding_box(self, resolved: &ResolvedStyle) -> Self {
        self.deflate(resolved.border.insets())
    }

    /// The rect a node's background and half-block edges reach: the layout rect, or the padding
    /// box under [`BackgroundClip::PaddingBox`].
    pub(crate) fn background_box(self, resolved: &ResolvedStyle) -> Self {
        match resolved.background_clip {
            BackgroundClip::BorderBox => self,
            BackgroundClip::PaddingBox => self.padding_box(resolved),
        }
    }

    /// The rect a node's background fills: its background box, minus any cell a half-block edge
    /// takes over.
    ///
    /// An edge cell is half fill and half the color behind the node, so the edge composes it
    /// in one write. A plain fill would blend the node's color in a second time and paint over
    /// the very color the outer half is there to show.
    pub(crate) fn without_half_block_edges(self, resolved: &ResolvedStyle) -> Self {
        let rect = self.background_box(resolved);
        if !resolved.draws_half_block_edges() {
            return rect;
        }
        rect.deflate(resolved.half_block_edges.one_cell_insets())
    }

    fn deflate(self, insets: EdgeInsets) -> Self {
        Self {
            x: self.x.saturating_add(i32::from(insets.left)),
            y: self.y.saturating_add(i32::from(insets.top)),
            width: self
                .width
                .saturating_sub(insets.left.saturating_add(insets.right)),
            height: self
                .height
                .saturating_sub(insets.top.saturating_add(insets.bottom)),
        }
    }
}

// ---------------------------------------------------------------------------
// Internal node storage
// ---------------------------------------------------------------------------

/// Editable text input state.
#[derive(Debug, Clone)]
pub(crate) struct InputState {
    /// Stored input content. Rendering may mask this, but storage remains unmasked.
    pub content: String,
    /// Cursor byte offset into `content`, always normalized to a grapheme boundary.
    pub cursor: usize,
    /// Selected byte range in `content`, normalized to grapheme boundaries.
    pub selection: Option<Range<usize>>,
    /// The fixed end of the selection, which shift-extension grows and shrinks from.
    ///
    /// Stored rather than derived from which end the cursor sits on, because a mouse drag
    /// extends its high end past the glyph under it — after a drag the cursor can match
    /// neither end of the range, leaving a derivation nothing to read.
    pub selection_anchor: Option<usize>,
    /// Whether Enter inserts newlines.
    pub multiline: bool,
    /// Optional display mask for password-like fields.
    pub mask: Option<char>,
    /// Display column a run of vertical motion is trying to hold, in terminal cells.
    ///
    /// Set by the first vertical motion and cleared by anything else. Without it, moving
    /// up through a short line would clamp the column and moving back down could not
    /// recover it, so the cursor would walk leftward down the content.
    pub goal_column: Option<u16>,
    /// Whether a cursor at the offset where a wrapped row ends is drawn at the end of that row
    /// rather than the start of the next. Set only by a motion or click that lands there from the
    /// row itself, such as End; any other cursor change clears it.
    pub cursor_at_row_end: bool,
}

impl InputState {
    /// Create input state with the cursor at the end of the initial content.
    pub(crate) fn new(content: impl Into<String>) -> Self {
        let content = content.into();
        let cursor = content.len();
        Self {
            content,
            cursor,
            selection: None,
            selection_anchor: None,
            multiline: false,
            mask: None,
            goal_column: None,
            cursor_at_row_end: false,
        }
    }

    /// Return the content that should be measured and painted.
    pub(crate) fn display_content(&self) -> String {
        input_display_content(&self.content, self.multiline, self.mask)
    }
}

/// Build the text displayed for an input value, which has a grapheme for each of the value's, so
/// a CRLF on a single line is one space.
pub(crate) fn input_display_content(value: &str, multiline: bool, mask: Option<char>) -> String {
    let value = if multiline {
        value.to_owned()
    } else {
        value.replace("\r\n", " ").replace('\n', " ")
    };

    let Some(mask) = mask else {
        return value;
    };

    value
        .graphemes(true)
        .map(|grapheme| {
            if grapheme == "\n" {
                "\n".to_owned()
            } else {
                mask.to_string()
            }
        })
        .collect()
}

/// The kind of a DOM node.
#[derive(Debug, Clone)]
pub(crate) enum NodeKind {
    /// Generic container.
    Box,
    /// Static text content, shared so views and measurement never copy it, and the runs of it
    /// drawn in a style of their own, empty for plain text.
    Text {
        content: Arc<str>,
        runs: Arc<[TextRun]>,
    },
    /// Editable text input.
    Input { state: InputState },
    /// Text content cycling on a timer.
    Frames {
        frames: Arc<[String]>,
        /// The runs of each frame, indexed as `frames`; empty for a plain frame.
        runs: Arc<[Vec<TextRun>]>,
        interval: Duration,
        /// When the cycle started. The current frame is computed from elapsed
        /// time, so cycling needs no per-flip mutation.
        started: Instant,
    },
    /// Cells the app draws itself. Shared so cloning the kind, which layout and paint do,
    /// never copies the cells.
    Canvas { buffer: Arc<CanvasBuffer> },
    /// Decoded pixels, shared the same way.
    Image { data: Arc<ImageData>, fit: ImageFit },
}

/// The frame index a frames node shows at `now`.
///
/// Computed from elapsed time rather than stored, so a flip is nothing but the
/// clock passing a boundary. An empty frame list, or a zero interval (which
/// would flip infinitely fast), pins the index at zero.
pub(crate) fn frames_index(
    count: usize,
    interval: Duration,
    started: Instant,
    now: Instant,
) -> usize {
    if count == 0 || interval.is_zero() {
        return 0;
    }
    let elapsed = now.saturating_duration_since(started).as_nanos();
    (elapsed / interval.as_nanos()) as usize % count
}

/// Internal representation of a DOM node, stored in the arena.
#[derive(Debug)]
pub(crate) struct NodeData {
    /// The node kind.
    pub kind: NodeKind,
    /// Parent node, if any.
    pub parent: Option<NodeId>,
    /// Ordered list of child nodes.
    pub children: Vec<NodeId>,
    /// Inline style.
    pub style: Style,
    /// Cached resolved style. Set to `None` to mark as dirty.
    ///
    /// Behind an `Arc` because the cache is read far more than it is filled: a
    /// frame resolves every node several times over, and `ResolvedStyle` is 408
    /// bytes, so handing out copies made the hit path a memcpy over payloads
    /// too large to stay in L1. A hit is now a pointer copy and one atomic, and
    /// never touches the payload at all.
    pub resolved_style: RwLock<Option<Arc<ResolvedStyle>>>,
    /// Transition configs for animatable properties.
    pub transition_configs: HashMap<TransitionProperty, TransitionConfig>,
    /// Arbitrary string attributes.
    pub attrs: HashMap<String, String>,
}

impl NodeData {
    /// Create a new box node.
    pub fn box_node() -> Self {
        Self {
            kind: NodeKind::Box,
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }

    /// Create a new text node.
    pub fn text(content: impl Into<String>) -> Self {
        Self {
            kind: NodeKind::Text {
                content: Arc::from(content.into()),
                runs: Arc::new([]),
            },
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }

    /// Create a new input node.
    pub fn input(content: impl Into<String>) -> Self {
        Self {
            kind: NodeKind::Input {
                state: InputState::new(content),
            },
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }

    /// Create a new image node with an empty image.
    pub fn image() -> Self {
        Self {
            kind: NodeKind::Image {
                data: Arc::new(ImageData::default()),
                fit: ImageFit::default(),
            },
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }

    /// Create a new canvas node with an empty buffer.
    pub fn canvas() -> Self {
        Self {
            kind: NodeKind::Canvas {
                buffer: Arc::new(CanvasBuffer::default()),
            },
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }

    /// Create a new frames node starting its cycle at `started`.
    pub fn frames(
        frames: Vec<String>,
        runs: Vec<Vec<TextRun>>,
        interval: Duration,
        started: Instant,
    ) -> Self {
        Self {
            kind: NodeKind::Frames {
                frames: frames.into(),
                runs: runs.into(),
                interval,
                started,
            },
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            resolved_style: RwLock::new(None),
            transition_configs: HashMap::new(),
            attrs: HashMap::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Public view — returned by Document::node
// ---------------------------------------------------------------------------

/// Read-only snapshot of a node's public state.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NodeView {
    /// The node's ID.
    pub id: NodeId,
    /// The node kind (public-facing).
    pub kind: NodeKindView,
    /// Parent node, if any.
    pub parent: Option<NodeId>,
    /// Ordered list of child node IDs.
    pub children: Vec<NodeId>,
    /// Computed layout, if layout has been run.
    pub layout: Option<LayoutView>,
    /// Arbitrary string attributes.
    pub attrs: HashMap<String, String>,
}

/// Public-facing node kind.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum NodeKindView {
    /// Generic container.
    Box,
    /// Static text content.
    #[non_exhaustive]
    Text {
        /// The text content.
        content: Arc<str>,
        /// The parts of `content` drawn in a style of their own, set with
        /// [`Document::set_text_spans`](crate::Document::set_text_spans). Empty for plain text.
        runs: Arc<[TextRun]>,
    },
    /// Editable text input state snapshot.
    #[non_exhaustive]
    Input {
        /// Stored input value.
        value: String,
        /// Cursor byte offset into `value`.
        cursor: usize,
        /// Selected byte range in `value`, if any.
        selection: Option<Range<usize>>,
        /// Whether the input accepts newlines.
        multiline: bool,
        /// Optional display mask for password-like fields.
        mask: Option<char>,
        /// Whether a cursor where a wrapped row ends is drawn at the end of that row rather
        /// than the start of the next.
        cursor_at_row_end: bool,
    },
    /// Timed frame-cycling content snapshot.
    #[non_exhaustive]
    Frames {
        /// The frame contents, cycled in order.
        frames: Arc<[String]>,
        /// The runs of each frame drawn in a style of their own, indexed as `frames`: empty
        /// for a plain frame.
        runs: Arc<[Vec<TextRun>]>,
        /// Time each frame is shown.
        interval: Duration,
        /// Index of the frame showing at the time of this snapshot.
        current: usize,
    },
    /// Cells the app draws itself.
    #[non_exhaustive]
    Canvas {
        /// The buffer last given to [`Document::set_canvas`](crate::Document::set_canvas).
        buffer: Arc<CanvasBuffer>,
    },
    /// Decoded pixels.
    #[non_exhaustive]
    Image {
        /// The image last given to [`Document::set_image`](crate::Document::set_image).
        data: Arc<ImageData>,
        /// How it fills the content box.
        fit: ImageFit,
    },
}

impl NodeKind {
    /// Convert to the public-facing view, as of `now`.
    ///
    /// The instant matters only to frames nodes, whose current frame is a
    /// function of elapsed time.
    pub fn to_view(&self, now: Instant) -> NodeKindView {
        match self {
            NodeKind::Box => NodeKindView::Box,
            NodeKind::Text { content, runs } => NodeKindView::Text {
                content: content.clone(),
                runs: runs.clone(),
            },
            NodeKind::Input { state } => NodeKindView::Input {
                value: state.content.clone(),
                cursor: state.cursor,
                selection: state.selection.clone(),
                multiline: state.multiline,
                mask: state.mask,
                cursor_at_row_end: state.cursor_at_row_end,
            },
            NodeKind::Frames {
                frames,
                runs,
                interval,
                started,
            } => NodeKindView::Frames {
                frames: frames.clone(),
                runs: runs.clone(),
                interval: *interval,
                current: frames_index(frames.len(), *interval, *started, now),
            },
            NodeKind::Canvas { buffer } => NodeKindView::Canvas {
                buffer: buffer.clone(),
            },
            NodeKind::Image { data, fit } => NodeKindView::Image {
                data: data.clone(),
                fit: *fit,
            },
        }
    }
}
