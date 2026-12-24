#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tuidom::animation::{
    AnimatableProperty, AnimationHandle, Easing, KeyframeAnimation, TransitionConfig,
    TransitionProperty,
};
use tuidom::style::{
    AnchorAxis, AnchorEdge, Anchored, Border, BorderCharset, Color, EdgeInsets, FlexDirection,
    Length, Position, Sides, Style,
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

/// Where a [`Toaster`] puts its toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastPlacement {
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

impl ToastPlacement {
    fn top(self) -> bool {
        matches!(
            self,
            ToastPlacement::TopLeft | ToastPlacement::TopCenter | ToastPlacement::TopRight
        )
    }

    fn x_edge(self) -> AnchorEdge {
        match self {
            ToastPlacement::TopLeft | ToastPlacement::BottomLeft => AnchorEdge::Start,
            ToastPlacement::TopCenter | ToastPlacement::BottomCenter => AnchorEdge::Center,
            ToastPlacement::TopRight | ToastPlacement::BottomRight => AnchorEdge::End,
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
        Position::Anchored(Anchored::new(root, x, y))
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
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Toast {
    /// The first line, in bold.
    pub title: String,
    /// A second line in `--muted-foreground`, left out when empty.
    pub description: String,
    /// Colors the bars down the toast's sides.
    pub tone: Tone,
    /// How long it shows before it leaves; `None` keeps it until it is dismissed.
    pub duration: Option<Duration>,
}

/// An empty toast that shows for four seconds.
impl Default for Toast {
    fn default() -> Self {
        Toast {
            title: String::new(),
            description: String::new(),
            tone: Tone::default(),
            duration: Some(LIFETIME),
        }
    }
}

impl Toast {
    /// A toast of its title alone, in [`Tone::Default`], showing for four seconds.
    pub fn new(title: impl Into<String>) -> Self {
        Toast {
            title: title.into(),
            ..Toast::default()
        }
    }

    /// Sets the second line.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Sets the color of the bars down the toast's sides.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets how long the toast shows before it leaves.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Keeps the toast until it is clicked or [dismissed](ToasterHandle::dismiss).
    pub fn persistent(mut self) -> Self {
        self.duration = None;
        self
    }
}

/// Names a toast [`ToasterHandle::show`] showed, for [`dismiss`](ToasterHandle::dismiss) and
/// [`update`](ToasterHandle::update).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

/// Shared by every toaster, so an id names nothing in another one.
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The handle [`use_toaster`] returns, for showing toasts from anywhere inside a
/// [`Toaster`].
///
/// `Copy`, so listeners and spawned tasks can each capture it.
#[derive(Clone, Copy)]
pub struct ToasterHandle {
    /// Every mounted toast, oldest first, including those sliding out.
    shown: Signal<Vec<Shown>>,
    /// Measured toasts' heights. A toast joins the tower once it is measured.
    heights: Signal<Vec<(ToastId, u16)>>,
    placement: Signal<ToastPlacement>,
    width: Signal<u16>,
}

/// A mounted toast.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    id: ToastId,
    /// Counts the updates, each of which starts the toast's time again.
    revision: u64,
    /// Whether it is sliding out, and so has already left the tower. Held with the toast, so
    /// that a toast is checked and changed in one write.
    leaving: bool,
    toast: Toast,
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
    /// Show `toast` at the edge of the tower, pushing any already showing further in. It slides
    /// out after its [`duration`](Toast::duration); a click dismisses it sooner.
    pub fn show(&self, toast: Toast) -> ToastId {
        let id = ToastId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        self.shown.update(|shown| {
            shown.push(Shown {
                id,
                revision: 0,
                leaving: false,
                toast,
            });
        });
        id
    }

    /// Slide the toast `id` names out. Does nothing for one that is gone or leaving already.
    pub fn dismiss(&self, id: ToastId) {
        self.change(id, |shown| shown.leaving = true);
    }

    /// Replace the content of the toast `id` names, where it is, and start its time again.
    /// Does nothing for one that is gone or leaving.
    pub fn update(&self, id: ToastId, toast: Toast) {
        self.change(id, |shown| {
            shown.revision += 1;
            shown.toast = toast;
        });
    }

    /// Apply `change` to the toast `id` names, unless it is gone or leaving. Subscribes a
    /// calling effect to nothing.
    fn change(&self, id: ToastId, change: impl FnOnce(&mut Shown)) {
        let stays = |shown: &Shown| shown.id == id && !shown.leaving;
        // Checked first, so that a call for no toast reruns nothing.
        let found = untracked(|| self.shown.try_with(|shown| shown.iter().any(stays)));
        if found != Some(true) {
            return;
        }
        self.shown.update(|shown| {
            if let Some(shown) = shown.iter_mut().find(|shown| stays(shown)) {
                change(shown);
            }
        });
    }

    fn remove(&self, id: ToastId) {
        self.shown
            .update(|shown| shown.retain(|shown| shown.id != id));
        self.heights
            .update(|heights| heights.retain(|(measured, _)| *measured != id));
    }

    fn measure(&self, id: ToastId, height: u16) {
        self.heights.update(|heights| {
            match heights.iter_mut().find(|(measured, _)| *measured == id) {
                Some(entry) => entry.1 = height,
                None => heights.push((id, height)),
            }
        });
    }

    /// The toast's slot, newest nearest the edge, or `None` while it is unmeasured or leaving.
    fn slot(&self, id: ToastId) -> Option<Slot> {
        let heights = self.heights.get();
        let shown = self.shown.get();
        let tower = shown
            .iter()
            .rev()
            .filter(|shown| !shown.leaving)
            .filter_map(|shown| {
                let height = heights
                    .iter()
                    .find(|(measured, _)| *measured == shown.id)?
                    .1;
                Some((shown.id, height))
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

/// The handle of the nearest [`Toaster`] above, or `None` when there is none.
///
/// Read it in a component body or a listener. A spawned task sees no context, so it takes the
/// handle with it.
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
    #[prop(default)] placement: ToastPlacement,
    #[prop(default = 40)] width: u16,
    children: Children,
) -> View {
    let toaster = ToasterHandle {
        shown: state(Vec::new()),
        heights: state(Vec::new()),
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
                    each _, shown in toaster.shown.get() key = shown.id {
                        ToastCard { number: shown.id.0, toast: shown.toast.clone() }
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
    placement: ToastPlacement,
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
fn ToastCard(number: u64, toast: Toast) -> View {
    // A signal of the id itself could not be read, as an id has no default.
    let id = move || ToastId(number.get());
    let shape = use_shape();
    let toaster = use_toaster();
    let card = node_ref();
    // The running lifetime, with the revision it was started for.
    let lifetime = state(None::<(u64, AnimationHandle)>);
    let exit = state(None::<AnimationHandle>);
    // Where the toast last sat in the tower, kept so a leaving toast slides out from there.
    let placed = state(None::<Slot>);

    // The toaster's entry for this card, which `update` changes under the same key.
    let entry = derived(move || {
        let id = id();
        toaster.and_then(|toaster| {
            toaster
                .shown
                .with(|shown| shown.iter().find(|shown| shown.id == id).cloned())
        })
    });
    let content = derived(move || entry.get().map_or_else(|| toast.get(), |shown| shown.toast));
    let revision = derived(move || entry.get().map(|shown| shown.revision));
    let leaving = derived(move || entry.get().is_some_and(|shown| shown.leaving));

    let cancel_lifetime = move || {
        if let (Some((_, handle)), Some(doc)) = (lifetime.get(), card.document()) {
            doc.cancel_animation(handle);
        }
    };

    // A keyframe animation with no keyframes is a timer on the document clock, which is the
    // clock tests advance.
    on_mount(move || {
        effect(move || {
            let Some(revision) = revision.get() else {
                return;
            };
            untracked(|| {
                if leaving.get() {
                    return;
                }
                cancel_lifetime();
                let started = content
                    .get()
                    .duration
                    .and_then(|duration| card.animate(KeyframeAnimation::new(duration)));
                lifetime.set(started.map(|handle| (revision, handle)));
            });
        });
    });

    if let Some(toaster) = toaster {
        effect(move || {
            if let Some(slot) = toaster.slot(id()) {
                placed.set(Some(slot));
            }
        });
        effect(move || {
            if !leaving.get() || exit.get().is_some() {
                return;
            }
            untracked(|| {
                cancel_lifetime();
                if placed.get().is_some() {
                    let to = toaster.placement.get().offstage(toaster.width.get());
                    exit.set(card.animate(slide_out(to)));
                } else {
                    toaster.remove(id());
                }
            });
        });
    }

    let measured = move || {
        let (Some(toaster), Some(layout)) = (toaster, card.layout()) else {
            return;
        };
        let first = untracked(|| placed.get().is_none());
        toaster.measure(id(), layout.rect.height);
        if first {
            let from = toaster.placement.get().offstage(toaster.width.get());
            card.animate(slide_in(from));
        }
    };
    let ended = move |handle: AnimationHandle| {
        let Some(toaster) = toaster else { return };
        // A lifetime that ends after an update was accepted, but before the effect above has
        // replaced it, counts for nothing.
        let ran_out = lifetime
            .get()
            .is_some_and(|(started, current)| current == handle && revision.get() == Some(started));
        if ran_out {
            toaster.dismiss(id());
        } else if Some(handle) == exit.get() {
            toaster.remove(id());
        }
    };
    let width = move || toaster.map_or(0, |toaster| toaster.width.get());
    let slot = derived(move || {
        let placement =
            toaster.map_or_else(ToastPlacement::default, |toaster| toaster.placement.get());
        slot_style(width(), placement, placed.get())
    });
    let frame = derived(move || card_style(&shape.get(), content.get().tone, width()));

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
                        toaster.dismiss(id());
                    }
                },
                on_size_change: move || measured(),
                on_animation_end: move |ev| ended(ev.handle),
                text(content.get().title) { style: title_style() },
                if !content.get().description.is_empty() {
                    text(content.get().description) { style: description_style() }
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
fn slot_style(width: u16, placement: ToastPlacement, placed: Option<Slot>) -> Style {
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
