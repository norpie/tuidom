#[cfg(test)]
mod tests;

use std::time::Duration;

use tuidom::animation::{
    AnimatableProperty, AnimationHandle, Easing, KeyframeAnimation, TransitionConfig,
    TransitionProperty,
};
use tuidom::style::{
    AnchorAxis, AnchorEdge, Border, BorderCharset, Color, EdgeInsets, FlexDirection, Length,
    Position, Sides, Style,
};
use tuidom_ui::{
    Children, Signal, View, component, derived, effect, fragment, node_ref, on_mount,
    provide_context, state, untracked, use_context, use_document, view,
};

use crate::theme::{Density, Shape, Theme, use_shape, use_theme};
use crate::tone::Tone;

/// How long a toast shows before it leaves.
const LIFETIME: Duration = Duration::from_secs(4);
/// How long a toast takes to slide in.
const ENTER: Duration = Duration::from_millis(400);
/// How long a dismissed toast takes to slide out.
const EXIT: Duration = Duration::from_millis(200);
/// How long the tower takes to move along, and a toast to fade as it crosses the visible limit.
/// Short, since the move is a few whole rows and a slow one shows each step.
const SHIFT: Duration = Duration::from_millis(150);
/// CSS's `ease`, which svelte-sonner's transitions use.
const EASE: Easing = Easing::CubicBezier(0.25, 0.1, 0.25, 1.0);
/// Rows between toasts in the tower.
const GAP: u16 = 1;
/// Columns and rows between the tower and the screen's edges.
const INSET: (i32, i32) = (2, 1);
/// How many toasts nearest the edge are shown. The rest wait, invisible, for those ahead to
/// leave.
const VISIBLE: usize = 3;

/// The tone bars down a toast's sides, each against the outer edge of its cell. Block Elements
/// has no right quarter block, so `🮇` comes from Symbols for Legacy Computing, which a terminal
/// that draws block characters itself shows and a font may lack.
const BARS: BorderCharset = BorderCharset {
    left: '▎',
    right: '🮇',
    ..BorderCharset::single()
};

/// Where a [`Toaster`](fn@Toaster) puts its toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// The top-left corner.
    TopLeft,
    /// Centered along the top edge.
    TopCenter,
    /// The top-right corner.
    #[default]
    TopRight,
    /// The bottom-left corner.
    BottomLeft,
    /// Centered along the bottom edge.
    BottomCenter,
    /// The bottom-right corner.
    BottomRight,
}

impl Placement {
    fn top(self) -> bool {
        matches!(
            self,
            Placement::TopLeft | Placement::TopCenter | Placement::TopRight
        )
    }

    fn x_edge(self) -> AnchorEdge {
        match self {
            Placement::TopLeft | Placement::BottomLeft => AnchorEdge::Start,
            Placement::TopCenter | Placement::BottomCenter => AnchorEdge::Center,
            Placement::TopRight | Placement::BottomRight => AnchorEdge::End,
        }
    }

    /// The stack box's anchoring against the screen. The box is empty, so this is the point the
    /// toasts are placed from.
    fn anchor(self, root: tuidom::NodeId) -> Position {
        let (x_edge, x_offset) = match self.x_edge() {
            AnchorEdge::Start => (AnchorEdge::Start, INSET.0),
            AnchorEdge::Center => (AnchorEdge::Center, 0),
            AnchorEdge::End => (AnchorEdge::End, -INSET.0),
        };
        let (y_edge, y_offset) = if self.top() {
            (AnchorEdge::Start, INSET.1)
        } else {
            (AnchorEdge::End, -INSET.1)
        };
        let mut x = AnchorAxis::new(x_edge, x_edge);
        x.offset = x_offset;
        let mut y = AnchorAxis::new(y_edge, y_edge);
        y.offset = y_offset;
        Position::Anchored { anchor: root, x, y }
    }

    /// A toast's left edge against the anchor point.
    fn x(self, width: u16) -> i32 {
        let width = i32::from(width);
        match self.x_edge() {
            AnchorEdge::Start => 0,
            AnchorEdge::Center => -(width / 2),
            AnchorEdge::End => -width,
        }
    }

    /// A toast's top edge against the anchor point, `offset` rows into the tower.
    fn y(self, offset: u16, height: u16) -> i32 {
        if self.top() {
            i32::from(offset)
        } else {
            -i32::from(offset + height)
        }
    }

    /// The offset from its slot a toast enters from and leaves to: just off the screen's side
    /// for a corner placement, where crossing its width gives the slide a cell for every frame,
    /// or a row past the tower's edge for a centered one, which has no side to come from.
    fn offstage(self, width: u16) -> (i32, i32) {
        let width = i32::from(width);
        match self.x_edge() {
            AnchorEdge::Start => (-(width + INSET.0), 0),
            AnchorEdge::End => (width + INSET.0, 0),
            AnchorEdge::Center => (0, if self.top() { -1 } else { 1 }),
        }
    }
}

/// A notification for [`ToasterHandle::show`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Toast {
    /// The first line, in bold.
    pub title: String,
    /// A second line in `--muted-foreground`, left out when empty.
    pub description: String,
    /// Colors the bars down the toast's sides.
    pub tone: Tone,
}

/// The handle [`use_toaster`] returns, for showing toasts from anywhere inside a
/// [`Toaster`](fn@Toaster).
///
/// `Copy`, so a listener captures it from the component body that read it.
#[derive(Clone, Copy)]
pub struct ToasterHandle {
    /// Every mounted toast, oldest first, including those sliding out.
    shown: Signal<Vec<(u64, Toast)>>,
    next: Signal<u64>,
    /// Measured toasts' heights. A toast joins the tower once it is measured.
    heights: Signal<Vec<(u64, u16)>>,
    /// Toasts sliding out, which have already left the tower.
    leaving: Signal<Vec<u64>>,
    placement: Signal<Placement>,
    width: Signal<u16>,
}

/// Where a toast sits in the tower.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    /// Rows from the tower's edge to the toast.
    offset: u16,
    height: u16,
    /// Whether the toast is among the [`VISIBLE`] nearest the edge.
    shown: bool,
}

impl ToasterHandle {
    /// Show `toast` at the edge of the tower, pushing any already showing further in. It shows
    /// for four seconds and slides out; a click dismisses it sooner.
    pub fn show(&self, toast: Toast) {
        let id = self.next.get();
        self.next.set(id + 1);
        self.shown.update(|shown| shown.push((id, toast)));
    }

    fn dismiss(&self, id: u64) {
        if !self.leaving.with(|leaving| leaving.contains(&id)) {
            self.leaving.update(|leaving| leaving.push(id));
        }
    }

    fn remove(&self, id: u64) {
        self.shown
            .update(|shown| shown.retain(|(shown, _)| *shown != id));
        self.heights
            .update(|heights| heights.retain(|(measured, _)| *measured != id));
        self.leaving
            .update(|leaving| leaving.retain(|left| *left != id));
    }

    fn measure(&self, id: u64, height: u16) {
        self.heights.update(|heights| {
            match heights.iter_mut().find(|(measured, _)| *measured == id) {
                Some(entry) => entry.1 = height,
                None => heights.push((id, height)),
            }
        });
    }

    /// The toast's slot, newest nearest the edge, or `None` while it is unmeasured or leaving.
    fn slot(&self, id: u64) -> Option<Slot> {
        let leaving = self.leaving.get();
        let heights = self.heights.get();
        let shown = self.shown.get();
        let tower = shown.iter().rev().filter_map(|(shown, _)| {
            let height = heights.iter().find(|(measured, _)| measured == shown)?.1;
            (!leaving.contains(shown)).then_some((*shown, height))
        });
        let mut offset = 0;
        for (index, (toast, height)) in tower.enumerate() {
            if toast == id {
                return Some(Slot {
                    offset,
                    height,
                    shown: index < VISIBLE,
                });
            }
            offset += height + GAP;
        }
        None
    }
}

/// The handle of the nearest [`Toaster`](fn@Toaster) above, or `None` when there is none.
///
/// Read it in a component body. Listeners run with no scope, so a handler that shows a toast
/// captures the handle from the body.
pub fn use_toaster() -> Option<ToasterHandle> {
    use_context::<ToasterHandle>()
}

/// Shows the toasts that components inside `children` send through [`use_toaster`].
///
/// Wrap the app in it once. The toasts form a tower in `placement`, the top-right corner unless
/// set, over everything else, in `--popover`. The newest is nearest the screen's edge, pushing
/// the others along. In a corner, toasts slide in from the screen's side and back out to it; a
/// centered tower fades them in and out a row past its edge. Toasts are
/// `width` cells wide and wrap their text, and only the three nearest the edge are shown. Only
/// the toasts themselves take presses, so the app around them stays usable. `Toaster` adds no
/// box of its own around `children`.
///
/// `style` is merged over the style of the stack the toasts are placed in, an empty box at the
/// tower's corner.
#[component]
pub fn Toaster(
    #[prop(default)] style: Style,
    #[prop(default)] placement: Placement,
    #[prop(default = 40)] width: u16,
    children: Children,
) -> View {
    let toaster = ToasterHandle {
        shown: state(Vec::new()),
        next: state(0),
        heights: state(Vec::new()),
        leaving: state(Vec::new()),
        placement,
        width,
    };
    provide_context(toaster);
    let theme = use_theme();
    let root = use_document().map(|doc| doc.root());
    let stack = derived(move || {
        let mut stack = stack_style(root, theme, placement.get());
        stack.merge(&style.get());
        stack
    });

    fragment(vec![
        View::from(children),
        view! {
            portal {
                box {
                    style: stack.get(),
                    each _, (id, toast) in toaster.shown.get() key = id {
                        ToastCard { id: id, toast: toast.clone() }
                    },
                }
            }
        },
    ])
}

/// The empty box toasts are placed from, at the tower's corner of the screen. The palette is
/// declared on it because the portal mounts it outside any `ThemeScope` the toaster sits in.
fn stack_style(
    root: Option<tuidom::NodeId>,
    theme: Option<Signal<Theme>>,
    placement: Placement,
) -> Style {
    let mut style = Style::new();
    if let Some(theme) = theme {
        theme.get().palette.declare_on(&mut style);
    }
    style.width(Length::Cells(0));
    style.height(Length::Cells(0));
    if let Some(root) = root {
        style.position(placement.anchor(root));
    }
    style
}

/// A toast as two boxes: the slot, which the tower moves, and the card inside it, which slides
/// in and out. Kept apart so a slide still running when the tower moves does not hold the card
/// to the slide's pace.
#[component]
fn ToastCard(id: u64, toast: Toast) -> View {
    let shape = use_shape();
    let toaster = use_toaster();
    let card = node_ref();
    let lifetime = state(None::<AnimationHandle>);
    let exit = state(None::<AnimationHandle>);
    // Where the toast last sat in the tower, kept so a leaving toast slides out from there.
    let placed = state(None::<Slot>);

    // A keyframe animation with no keyframes is a timer on the document clock, which is the
    // clock tests advance.
    on_mount(move || {
        lifetime.set(card.animate(KeyframeAnimation::new(LIFETIME)));
    });

    if let Some(toaster) = toaster {
        effect(move || {
            if let Some(slot) = toaster.slot(id.get()) {
                placed.set(Some(slot));
            }
        });
        effect(move || {
            let id = id.get();
            if !toaster.leaving.with(|leaving| leaving.contains(&id)) || exit.get().is_some() {
                return;
            }
            untracked(|| {
                if let (Some(handle), Some(doc)) = (lifetime.get(), card.document()) {
                    doc.cancel_animation(handle);
                }
                if placed.get().is_some() {
                    let to = toaster.placement.get().offstage(toaster.width.get());
                    exit.set(card.animate(slide_out(to)));
                } else {
                    toaster.remove(id);
                }
            });
        });
    }

    let measured = move || {
        let (Some(toaster), Some(layout)) = (toaster, card.layout()) else {
            return;
        };
        let first = untracked(|| placed.get().is_none());
        toaster.measure(id.get(), layout.rect.height);
        if first {
            let from = toaster.placement.get().offstage(toaster.width.get());
            card.animate(slide_in(from));
        }
    };
    let ended = move |handle: AnimationHandle| {
        let Some(toaster) = toaster else { return };
        if Some(handle) == lifetime.get() {
            toaster.dismiss(id.get());
        } else if Some(handle) == exit.get() {
            toaster.remove(id.get());
        }
    };
    let width = move || toaster.map_or(0, |toaster| toaster.width.get());
    let slot = derived(move || {
        let placement = toaster.map_or_else(Placement::default, |toaster| toaster.placement.get());
        slot_style(width(), placement, placed.get())
    });
    let frame = derived(move || card_style(&shape.get(), toast.get().tone, width()));

    view! {
        box {
            style: slot.get(),
            transitions: [
                TransitionConfig::new(TransitionProperty::Position, SHIFT, EASE),
                TransitionConfig::new(TransitionProperty::Opacity, SHIFT, EASE),
            ],
            box {
                ref: card,
                style: frame.get(),
                on_click: move || {
                    if let Some(toaster) = toaster {
                        toaster.dismiss(id.get());
                    }
                },
                on_size_change: move || measured(),
                on_animation_end: move |ev| ended(ev.handle),
                text(toast.get().title) { style: title_style() },
                if !toast.get().description.is_empty() {
                    text(toast.get().description) { style: description_style() }
                },
            }
        }
    }
}

/// From `offset` past the slot, invisible, into it.
fn slide_in((x, y): (i32, i32)) -> KeyframeAnimation {
    KeyframeAnimation::new(ENTER).easing(EASE).keyframe(
        0.0,
        [
            AnimatableProperty::Position { x, y },
            AnimatableProperty::Opacity(0.0),
        ],
    )
}

/// From the slot out to `offset` past it, fading. The end event removes the toast while the
/// last, invisible frame is still held.
fn slide_out((x, y): (i32, i32)) -> KeyframeAnimation {
    KeyframeAnimation::new(EXIT).easing(EASE).keyframe(
        100.0,
        [
            AnimatableProperty::Position { x, y },
            AnimatableProperty::Opacity(0.0),
        ],
    )
}

/// The toast's place in the tower, or invisible at the anchor until it has been measured.
fn slot_style(width: u16, placement: Placement, placed: Option<Slot>) -> Style {
    let mut style = Style::new();
    let (y, opacity) = match placed {
        Some(slot) => (
            placement.y(slot.offset, slot.height),
            if slot.shown { 1.0 } else { 0.0 },
        ),
        None => (0, 0.0),
    };
    style.position(Position::Absolute {
        x: placement.x(width),
        y,
    });
    style.opacity(opacity);
    style
}

fn card_style(shape: &Shape, tone: Tone, width: u16) -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.flex_direction(FlexDirection::Column);
    style.width(Length::Cells(width));
    style.background(Color::var("--popover"));
    style.border(Border::new(BARS).with_sides(Sides::new(false, true, false, true)));
    style.border_color(tone.color());
    let padding = match shape.density {
        Density::Compact => 1,
        Density::Comfortable => 2,
    };
    style.padding(EdgeInsets::symmetric(padding, 1));
    style
}

fn title_style() -> Style {
    let mut style = Style::new();
    style.bold(true);
    style.color(Color::var("--popover-foreground"));
    style
}

fn description_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
