//! Event types for DOM event handling.
//!
//! Events flow from the terminal through the render loop to registered handlers.

use std::sync::Arc;

mod key;

pub(crate) use key::convert_key_event;
pub use key::{KeyCode, KeyModifiers, MediaKeyCode, ModifierKeyCode};

use crate::animation::{AnimationHandle, TransitionProperty};
use crate::document::SelectionPoint;
use crate::id::NodeId;
use crate::performance::FrameMetrics;
use crate::terminal::TerminalInfo;

/// Keyboard bindings used by document-level focus default actions.
///
/// Each binding is a key plus the modifiers that must be held exactly, so Tab and
/// Ctrl+Tab can be bound apart from one another.
///
/// Fields may be added, so build one over the default: `FocusKeys { up: keys, ..Default::default() }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusKeys {
    /// Keys that move focus to the next focusable node in DOM order.
    pub next: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that move focus to the previous focusable node in DOM order.
    pub previous: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that move focus spatially upward.
    pub up: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that move focus spatially downward.
    pub down: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that move focus spatially left.
    pub left: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that move focus spatially right.
    pub right: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that clear the current focus.
    pub blur: Vec<(KeyCode, KeyModifiers)>,
}

impl Default for FocusKeys {
    fn default() -> Self {
        // Back-tab is its own key code rather than Tab plus shift, so the default
        // bindings all take an empty modifier set.
        let plain = KeyModifiers::empty();
        Self {
            next: vec![(KeyCode::Tab, plain)],
            previous: vec![(KeyCode::BackTab, plain)],
            up: vec![(KeyCode::Up, plain)],
            down: vec![(KeyCode::Down, plain)],
            left: vec![(KeyCode::Left, plain)],
            right: vec![(KeyCode::Right, plain)],
            blur: vec![(KeyCode::Esc, plain)],
        }
    }
}

/// Keyboard bindings used by document-level scroll default actions.
///
/// Shaped like [`FocusKeys`]: each binding is a key plus the modifiers that must be held
/// exactly. Scrolling routes from the keyboard target rootward to the nearest container
/// that can still move on the axis, the same walk a wheel takes — but unlike a wheel, a
/// key that finds no such container stops rather than doing nothing visible somewhere
/// else.
///
/// Fields may be added, so build one over the default: `ScrollKeys { up: keys, ..Default::default() }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollKeys {
    /// Keys that scroll up by one cell.
    pub up: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll down by one cell.
    pub down: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll left by one cell.
    pub left: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll right by one cell.
    pub right: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll up by one visible page.
    pub page_up: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll down by one visible page.
    pub page_down: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll to the top of the vertical range.
    pub start: Vec<(KeyCode, KeyModifiers)>,
    /// Keys that scroll to the bottom of the vertical range.
    pub end: Vec<(KeyCode, KeyModifiers)>,
}

impl Default for ScrollKeys {
    fn default() -> Self {
        // No arrows. They are spatial focus navigation, and a document where an arrow
        // sometimes moves focus and sometimes scrolls has no rule a user can learn.
        let plain = KeyModifiers::empty();
        Self {
            up: Vec::new(),
            down: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
            page_up: vec![(KeyCode::PageUp, plain)],
            page_down: vec![(KeyCode::PageDown, plain)],
            start: vec![(KeyCode::Home, plain)],
            end: vec![(KeyCode::End, plain)],
        }
    }
}

/// Opaque handle returned when registering an event listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ListenerHandle {
    pub(crate) document_id: u64,
    pub(crate) id: u64,
}

impl ListenerHandle {
    pub(crate) fn new(document_id: u64, id: u64) -> Self {
        Self { document_id, id }
    }
}

/// The current dispatch phase for a targeted event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EventPhase {
    /// A document-wide observer runs before target dispatch.
    Observe,
    /// Dispatch is invoking listeners on the target node.
    Target,
    /// Dispatch is invoking listeners on an ancestor of the target node.
    Bubble,
}

/// Relation between the focused/blurred target and the listener currently receiving the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusEventRelation {
    /// The current listener node is the node that gained or lost focus.
    SelfNode,
    /// The current listener node is an ancestor of the node that gained or lost focus.
    Descendant,
}

/// Mouse buttons reported by terminal mouse input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MouseButton {
    /// Primary mouse button.
    Left,
    /// Secondary mouse button.
    Right,
    /// Middle mouse button.
    Middle,
}

#[derive(Debug, Clone, Copy)]
struct TargetedMetadata {
    target: NodeId,
    current_target: NodeId,
    phase: EventPhase,
    propagation_stopped: bool,
}

impl TargetedMetadata {
    fn pending() -> Self {
        let pending = NodeId::scoped(0, 0);
        Self {
            target: pending,
            current_target: pending,
            phase: EventPhase::Target,
            propagation_stopped: false,
        }
    }

    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.target = target;
        self.current_target = current_target;
        self.phase = phase;
    }
}

/// A keyboard event.
#[derive(Debug, Clone)]
pub struct KeyEvent {
    /// The key that was pressed.
    pub code: KeyCode,
    /// Modifier keys held during the press.
    ///
    /// Terminals report a capital letter as its uppercase [`KeyCode::Char`] *and*
    /// [`KeyModifiers::SHIFT`], so shift being set does not imply a chord.
    pub modifiers: KeyModifiers,
    metadata: TargetedMetadata,
    default_prevented: bool,
    pub(crate) edits_input: bool,
}

impl KeyEvent {
    /// An unmodified key press. Test-only: every runtime path knows its modifiers and
    /// goes through [`with_modifiers`](Self::with_modifiers).
    #[cfg(test)]
    pub(crate) fn new(code: KeyCode) -> Self {
        Self::with_modifiers(code, KeyModifiers::empty())
    }

    pub(crate) fn with_modifiers(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self {
            code,
            modifiers,
            metadata: TargetedMetadata::pending(),
            default_prevented: false,
            edits_input: false,
        }
    }

    /// The node this event originally targeted.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Whether the focused Input will take this key, as typed text, a deletion, or a cursor
    /// move, once listeners have run and unless one of them prevents the default.
    ///
    /// A shortcut on an ancestor checks it to leave typing alone. Keys the Input has no use
    /// for, such as Esc, function keys, and control or alt chords other than ctrl+a, report
    /// `false` and still reach the shortcut, as does a motion the Input declines, like Up
    /// in a single-line Input. It is decided when the key arrives, so a listener that
    /// changes the Input before the default runs can make it wrong.
    pub fn edits_input(&self) -> bool {
        self.edits_input
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }

    /// Prevent document-level default handling for this key press.
    ///
    /// This does not stop propagation. Use [`stop_propagation`](Self::stop_propagation)
    /// when ancestor listeners should not receive the event.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Whether document-level default handling has been prevented.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }
}

/// A focus or blur event.
#[derive(Debug, Clone)]
pub struct FocusEvent {
    metadata: TargetedMetadata,
    relation: FocusEventRelation,
}

impl FocusEvent {
    pub(crate) fn new() -> Self {
        Self {
            metadata: TargetedMetadata::pending(),
            relation: FocusEventRelation::SelfNode,
        }
    }

    /// The node that gained or lost focus.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Whether the current listener node is the focused/blurred node or an ancestor.
    pub fn relation(&self) -> FocusEventRelation {
        self.relation
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A mouse button event.
#[derive(Debug, Clone)]
pub struct MouseEvent {
    /// X coordinate in terminal cells.
    pub x: i32,
    /// Y coordinate in terminal cells.
    pub y: i32,
    /// Mouse button involved in the event.
    pub button: MouseButton,
    /// Modifier keys held during the event.
    ///
    /// On a click these are the modifiers held at press time, not release.
    pub modifiers: KeyModifiers,
    metadata: TargetedMetadata,
    default_prevented: bool,
}

impl MouseEvent {
    #[cfg(test)]
    pub(crate) fn new(x: i32, y: i32, button: MouseButton) -> Self {
        Self::with_modifiers(x, y, button, KeyModifiers::empty())
    }

    pub(crate) fn with_modifiers(
        x: i32,
        y: i32,
        button: MouseButton,
        modifiers: KeyModifiers,
    ) -> Self {
        Self {
            x,
            y,
            button,
            modifiers,
            metadata: TargetedMetadata::pending(),
            default_prevented: false,
        }
    }

    /// Prevent document-level default handling for this mouse event.
    ///
    /// The only mouse default action is starting a text selection on left mouse
    /// down; preventing it also keeps the existing selection instead of clearing it.
    /// A prevented mouse down claims the press, so it sends no
    /// [`SelectionPressEvent`] either.
    /// This does not stop propagation. Use [`stop_propagation`](Self::stop_propagation)
    /// when ancestor listeners should not receive the event.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Whether document-level default handling has been prevented.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// The node this event originally targeted.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// The axis a wheel event scrolls along.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum WheelAxis {
    /// Vertical scrolling — the common mouse wheel.
    #[default]
    Vertical,
    /// Horizontal scrolling — tilt wheels and trackpads, where the terminal reports them.
    Horizontal,
}

/// A mouse wheel event.
#[derive(Debug, Clone)]
pub struct WheelEvent {
    /// X coordinate in terminal cells.
    pub x: i32,
    /// Y coordinate in terminal cells.
    pub y: i32,
    /// Signed wheel delta. Positive values move toward the start of the axis — up or
    /// left; negative values move toward the end — down or right.
    pub delta: i16,
    /// The axis this event scrolls along.
    pub axis: WheelAxis,
    /// Modifier keys held during the event.
    ///
    /// Terminals spell horizontal scrolling either as a native horizontal wheel or as
    /// shift plus a vertical one. A shift consumed to pick the axis is not reported here,
    /// so the same gesture carries the same modifiers under both spellings.
    pub modifiers: KeyModifiers,
    metadata: TargetedMetadata,
    default_prevented: bool,
}

impl WheelEvent {
    #[cfg(test)]
    pub(crate) fn new(x: i32, y: i32, delta: i16) -> Self {
        Self::with_modifiers(x, y, delta, KeyModifiers::empty())
    }

    pub(crate) fn with_modifiers(x: i32, y: i32, delta: i16, modifiers: KeyModifiers) -> Self {
        Self {
            x,
            y,
            delta,
            axis: WheelAxis::Vertical,
            modifiers,
            metadata: TargetedMetadata::pending(),
            default_prevented: false,
        }
    }

    pub(crate) fn horizontal_with_modifiers(
        x: i32,
        y: i32,
        delta: i16,
        modifiers: KeyModifiers,
    ) -> Self {
        Self {
            axis: WheelAxis::Horizontal,
            ..Self::with_modifiers(x, y, delta, modifiers)
        }
    }

    /// Prevent the default scroll this wheel would apply to a scrollable ancestor.
    ///
    /// This does not stop propagation. Use [`stop_propagation`](Self::stop_propagation)
    /// when ancestor listeners should not receive the event.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Whether the default scroll has been prevented.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// The node this event originally targeted.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A scroll offset change on an overflow container.
///
/// Fires on the container whose offset changed — from wheel input and imperative
/// scrolling alike. It does not bubble: scrolling is high-frequency, and like the DOM's
/// `scroll` event it reports a state change the engine has already applied, so it is
/// also delivered when the container is inert or disabled.
#[derive(Debug, Clone)]
pub struct ScrollEvent {
    /// The container's new horizontal scroll offset in terminal cells.
    pub x: u16,
    /// The container's new vertical scroll offset in terminal cells.
    pub y: u16,
    metadata: TargetedMetadata,
}

impl ScrollEvent {
    pub(crate) fn new(x: u16, y: u16) -> Self {
        Self {
            x,
            y,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The container whose scroll offset changed.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }
}

/// A node's content box changed size.
///
/// The content box is what is left inside the border and padding, the area a node draws its
/// own content into. Fires on the node once it is first laid out after a listener is added,
/// then whenever that size changes. A node out of layout, hidden or not yet attached,
/// reports zero by zero. A move alone fires nothing, and it does not bubble.
///
/// It is delivered before the frame that changed the size paints: the frame waits for its
/// listeners, lays out again, and shows what they changed. That repeats a few times at most, and
/// a frame stops waiting on listeners that take too long, so a change past either limit shows a
/// frame later.
#[derive(Debug, Clone)]
pub struct SizeChangeEvent {
    /// The content box's new width in terminal cells.
    pub width: u16,
    /// The content box's new height in terminal cells.
    pub height: u16,
    metadata: TargetedMetadata,
}

impl SizeChangeEvent {
    pub(crate) fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node whose size changed.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }
}

/// An `Input` node's value changed.
///
/// Fires on the input after a key press default action changes its value, and bubbles
/// like the DOM's `input` — register on a form-shaped container to observe every field
/// inside it. It reports a change the engine has already made, so there is nothing left
/// to prevent; suppress the change itself with `prevent_default()` on the key press,
/// which skips the default action that would have edited the value.
///
/// Only real changes fire it. A keystroke that edits nothing — backspace at the start of
/// the content, delete at the end — fires nothing, and neither does cursor or selection
/// movement, which leaves the value alone.
///
/// Programmatic writes through
/// [`set_input_value`](crate::Document::set_input_value) fire nothing either: the caller
/// already knows the value it just wrote, and reporting it back would loop a downstream
/// binding straight through itself.
#[derive(Debug, Clone)]
pub struct InputEvent {
    /// The input's value after the change.
    pub value: String,
    metadata: TargetedMetadata,
}

impl InputEvent {
    pub(crate) fn new(value: String) -> Self {
        Self {
            value,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The input whose value changed.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A completed property transition.
///
/// Fires on the transitioned node once the property settles on its target value,
/// and bubbles like the DOM's `transitionend` — a container can observe all of
/// its children's transitions. Like scroll, it reports a change the engine has
/// already made, so disabled or inert nodes do not swallow it.
///
/// Only completion fires it: a transition interrupted by a new target fires no
/// end event (the replacement fires its own), and a node removed mid-transition
/// fires none.
#[derive(Debug, Clone)]
pub struct TransitionEndEvent {
    /// The property that finished transitioning.
    pub property: TransitionProperty,
    metadata: TargetedMetadata,
}

impl TransitionEndEvent {
    pub(crate) fn new(property: TransitionProperty) -> Self {
        Self {
            property,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node whose transition finished.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A keyframe animation that ran all its iterations.
///
/// Fires on the animated node and bubbles, like the DOM's `animationend`. Like
/// transition end, it reports a change the engine has already made, so disabled
/// or inert nodes do not swallow it. Cancelled animations and removed nodes
/// fire no end event.
///
/// When it fires, the animation has been removed and the node has returned to
/// its underlying style — a handler that wants to hold the final state sets it
/// as the node's style here.
#[derive(Debug, Clone)]
pub struct AnimationEndEvent {
    /// The handle of the animation that finished.
    pub handle: AnimationHandle,
    metadata: TargetedMetadata,
}

impl AnimationEndEvent {
    pub(crate) fn new(handle: AnimationHandle) -> Self {
        Self {
            handle,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node whose animation finished.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A keyframe animation crossing an iteration boundary.
///
/// Fires on the animated node and bubbles, like the DOM's `animationiteration`.
/// Animation upkeep runs per frame, so when frames are coarser than iterations
/// — a long jump of a frozen test clock, a stalled terminal — boundaries
/// crossed within one frame coalesce into a single event carrying the latest
/// iteration count. The final boundary is reported as the end event instead.
#[derive(Debug, Clone)]
pub struct AnimationIterationEvent {
    /// The handle of the animation that crossed an iteration boundary.
    pub handle: AnimationHandle,
    /// Completed iterations so far (1-based).
    pub iteration: u64,
    metadata: TargetedMetadata,
}

impl AnimationIterationEvent {
    pub(crate) fn new(handle: AnimationHandle, iteration: u64) -> Self {
        Self {
            handle,
            iteration,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node whose animation crossed an iteration boundary.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// Which part of a drag a [`DragEvent`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DragPhase {
    /// The pointer moved with the button still held.
    Move,
    /// The button was released. Fires once, after at least one move.
    End,
}

/// Pointer movement during a press that a node took for dragging.
///
/// Dispatched only to that node, the nearest node on the pressed node's ancestor path with a
/// drag listener, and it does not bubble. Positions are screen cells, like a mouse event's.
#[derive(Debug, Clone)]
pub struct DragEvent {
    /// X coordinate of the pointer now.
    pub x: i32,
    /// Y coordinate of the pointer now.
    pub y: i32,
    /// X coordinate where the press started.
    pub origin_x: i32,
    /// Y coordinate where the press started.
    pub origin_y: i32,
    /// The button held down.
    pub button: MouseButton,
    /// Modifier keys held at press time.
    pub modifiers: KeyModifiers,
    /// Whether the pointer moved or the button was released.
    pub phase: DragPhase,
    metadata: TargetedMetadata,
}

impl DragEvent {
    pub(crate) fn new(x: i32, y: i32, press: &MouseEvent, phase: DragPhase) -> Self {
        Self {
            x,
            y,
            origin_x: press.x,
            origin_y: press.y,
            button: press.button,
            modifiers: press.modifiers,
            phase,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node that took the drag.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }
}

/// An unpressed pointer move onto a cell of a node, or of a node inside it.
///
/// Dispatched to the node under the pointer, then bubbling, ahead of the move's hover focus. A
/// move with a button held is a drag or a selection and dispatches none, and a move onto an
/// inert node reports a [`HoverOutsideEvent`] to the focus context instead. Positions are screen
/// cells, like a mouse event's.
#[derive(Debug, Clone)]
pub struct PointerMoveEvent {
    /// X coordinate of the pointer.
    pub x: i32,
    /// Y coordinate of the pointer.
    pub y: i32,
    metadata: TargetedMetadata,
}

impl PointerMoveEvent {
    pub(crate) fn new(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The node under the pointer.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// An unpressed pointer move that landed outside the active focus context.
///
/// Dispatched only to that context's node, and it does not bubble. Positions are screen cells,
/// like a mouse event's.
#[derive(Debug, Clone)]
pub struct HoverOutsideEvent {
    /// X coordinate of the pointer.
    pub x: i32,
    /// Y coordinate of the pointer.
    pub y: i32,
    metadata: TargetedMetadata,
}

impl HoverOutsideEvent {
    pub(crate) fn new(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            metadata: TargetedMetadata::pending(),
        }
    }

    /// The focus context's node.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }
}

/// A mouse press that landed outside the active focus context.
///
/// Dispatched only to that context's node, and it does not bubble. Positions are screen cells,
/// like a mouse event's.
#[derive(Debug, Clone)]
pub struct PressOutsideEvent {
    /// X coordinate in terminal cells.
    pub x: i32,
    /// Y coordinate in terminal cells.
    pub y: i32,
    /// Mouse button pressed.
    pub button: MouseButton,
    /// Modifier keys held during the press.
    pub modifiers: KeyModifiers,
    metadata: TargetedMetadata,
    passed_through: bool,
}

impl PressOutsideEvent {
    pub(crate) fn new(press: &MouseEvent) -> Self {
        Self {
            x: press.x,
            y: press.y,
            button: press.button,
            modifiers: press.modifiers,
            metadata: TargetedMetadata::pending(),
            passed_through: false,
        }
    }

    /// Let the press go on to the node under the pointer once the listeners have run.
    ///
    /// It goes on only if that node is no longer inert by then, which in practice means a
    /// listener closed the focus context. The press is then handled as if no context had been
    /// open: mouse down, selection press, click and selection drag all follow. Mouse-down
    /// observers already saw it and do not see it again. Otherwise, or without this
    /// call, the press and its release are consumed.
    pub fn pass_through(&mut self) {
        self.passed_through = true;
    }

    /// Whether a listener asked for the press to go on to its target.
    pub fn passed_through(&self) -> bool {
        self.passed_through
    }

    /// The focus context's node.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }
}

/// A document selection change.
///
/// Document-level like resize: selection is document state, so the event has no
/// target node and does not bubble. Fires only on actual change — from drag
/// movement, clearing, and pruning after DOM mutation alike.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SelectionChangeEvent {
    /// The new document-ordered selection, or `None` when it was cleared.
    pub selection: Option<(SelectionPoint, SelectionPoint)>,
}

/// A mouse press on selected text.
///
/// Targets the Text node under the pointer and bubbles, so a listener on a container sees
/// presses on the selected text inside it, and one on the root sees every one. It fires on
/// a press of any button whose cell shows a selected glyph, after the press's mouse down
/// and only when nothing claimed the press first: a prevented mouse down, a scrollbar, a
/// drag listener, or a focus context the press landed outside of.
#[derive(Debug, Clone)]
pub struct SelectionPressEvent {
    /// X coordinate in terminal cells.
    pub x: i32,
    /// Y coordinate in terminal cells.
    pub y: i32,
    /// Mouse button pressed.
    pub button: MouseButton,
    /// Modifier keys held during the press.
    pub modifiers: KeyModifiers,
    /// The document-ordered selection the press landed on.
    pub selection: (SelectionPoint, SelectionPoint),
    metadata: TargetedMetadata,
    default_prevented: bool,
}

impl SelectionPressEvent {
    pub(crate) fn new(press: &MouseEvent, selection: (SelectionPoint, SelectionPoint)) -> Self {
        Self {
            x: press.x,
            y: press.y,
            button: press.button,
            modifiers: press.modifiers,
            selection,
            metadata: TargetedMetadata::pending(),
            default_prevented: false,
        }
    }

    /// Prevent the press's selection default action.
    ///
    /// On a left press this keeps the selection instead of clearing it and starting a new
    /// drag. A right or middle press leaves the selection alone either way. The release
    /// still clicks.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Whether the selection default action has been prevented.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// The Text node the press landed on.
    pub fn target(&self) -> NodeId {
        self.metadata.target
    }

    /// The node whose listeners are currently being invoked.
    pub fn current_target(&self) -> NodeId {
        self.metadata.current_target
    }

    /// The current dispatch phase.
    pub fn phase(&self) -> EventPhase {
        self.metadata.phase
    }

    /// Stop this event from bubbling to ancestor nodes.
    pub fn stop_propagation(&mut self) {
        self.metadata.propagation_stopped = true;
    }

    /// Whether propagation to ancestor nodes has been stopped.
    pub fn propagation_stopped(&self) -> bool {
        self.metadata.propagation_stopped
    }
}

/// A selection drag finished with text selected.
///
/// Document-level like the selection change: it has no target node and does not bubble. It
/// fires once, on the release of a drag over document text that left a selection, and
/// carries where the drag ended, so a menu or toolbar can open there. A press that only
/// cleared the selection, a drag inside an Input, and keyboard extension fire nothing.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SelectionEndEvent {
    /// The document-ordered selection the drag left.
    pub selection: (SelectionPoint, SelectionPoint),
    /// X coordinate of the release, in terminal cells.
    pub x: i32,
    /// Y coordinate of the release, in terminal cells.
    pub y: i32,
    /// Modifier keys held at the release.
    pub modifiers: KeyModifiers,
}

/// A terminal resize event.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ResizeEvent {
    /// New width in terminal cells.
    pub width: u16,
    /// New height in terminal cells.
    pub height: u16,
}

/// The terminal window gained OS focus.
///
/// Document-level like resize: the window is not a node, so the event has no
/// target and does not bubble. This is the *window*, not the DOM — it says
/// nothing about which node is focused, and receiving it never moves DOM focus.
///
/// Only fires on terminals that report focus changes, and only while the runtime
/// has asked for them; a terminal that stays silent simply never sends one.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WindowFocusEvent;

/// The terminal window lost OS focus.
///
/// The counterpart to [`WindowFocusEvent`], with the same caveats: document-level,
/// no target, and unrelated to which node holds DOM focus. A typical use is
/// dimming a selection or pausing a spinner while the user is looking elsewhere.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WindowBlurEvent;

/// What the engine found out about the terminal.
///
/// Fired once when [`Document::run`](crate::Document::run) has probed the terminal, and again
/// whenever a resize changes the pixel size. Document-level like resize: no target, no
/// bubbling. [`Document::terminal`](crate::Document::terminal) returns the same value afterwards.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TerminalInfoEvent {
    /// The terminal as now known.
    pub info: TerminalInfo,
}

/// A completed frame, dispatched after it was flushed to the screen.
///
/// Post-frame is document-level like resize: a frame has no target node, so the
/// event does not bubble. It carries the metrics recorded for the frame that just
/// finished, so a handler reads them without a separate snapshot call.
///
/// Mutating the DOM from a post-frame handler schedules another frame, whose own
/// post-frame event fires in turn — the requestAnimationFrame contract. A handler
/// that mutates on every event therefore keeps the renderer permanently active;
/// pace the mutations (skip the write when nothing visible changed, or throttle
/// on time) to let the renderer go idle again.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PostFrameEvent {
    /// Metrics recorded for the frame that just finished.
    pub metrics: FrameMetrics,
    /// Frames per second as of this frame.
    pub fps: f64,
}

pub(crate) trait TargetedEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase);
    fn propagation_stopped(&self) -> bool;
}

impl TargetedEvent for KeyEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for FocusEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
        self.relation = if current_target == target {
            FocusEventRelation::SelfNode
        } else {
            FocusEventRelation::Descendant
        };
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for MouseEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for SelectionPressEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for WheelEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for ScrollEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    // Scroll events do not bubble, so propagation can never be observed mid-flight.
    fn propagation_stopped(&self) -> bool {
        false
    }
}

impl TargetedEvent for SizeChangeEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        false
    }
}

impl TargetedEvent for DragEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    // Drag events do not bubble, so propagation can never be observed mid-flight.
    fn propagation_stopped(&self) -> bool {
        false
    }
}

impl TargetedEvent for PointerMoveEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for HoverOutsideEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    // Hover events do not bubble, so propagation can never be observed mid-flight.
    fn propagation_stopped(&self) -> bool {
        false
    }
}

impl TargetedEvent for PressOutsideEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    // Press-outside events do not bubble, so propagation can never be observed mid-flight.
    fn propagation_stopped(&self) -> bool {
        false
    }
}

impl TargetedEvent for InputEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for TransitionEndEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for AnimationEndEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

impl TargetedEvent for AnimationIterationEvent {
    fn set_dispatch_state(&mut self, target: NodeId, current_target: NodeId, phase: EventPhase) {
        self.metadata
            .set_dispatch_state(target, current_target, phase);
    }

    fn propagation_stopped(&self) -> bool {
        self.propagation_stopped()
    }
}

pub(crate) type KeyEventHandler = Arc<dyn Fn(&mut KeyEvent) + Send + Sync + 'static>;
pub(crate) type FocusEventHandler = Arc<dyn Fn(&mut FocusEvent) + Send + Sync + 'static>;
pub(crate) type MouseEventHandler = Arc<dyn Fn(&mut MouseEvent) + Send + Sync + 'static>;
pub(crate) type MouseEventObserver = Arc<dyn Fn(&MouseEvent) + Send + Sync + 'static>;
pub(crate) type DragEventHandler = Arc<dyn Fn(&mut DragEvent) + Send + Sync + 'static>;
pub(crate) type HoverOutsideEventHandler =
    Arc<dyn Fn(&mut HoverOutsideEvent) + Send + Sync + 'static>;
pub(crate) type PointerMoveEventHandler =
    Arc<dyn Fn(&mut PointerMoveEvent) + Send + Sync + 'static>;
pub(crate) type PressOutsideEventHandler =
    Arc<dyn Fn(&mut PressOutsideEvent) + Send + Sync + 'static>;
pub(crate) type WheelEventHandler = Arc<dyn Fn(&mut WheelEvent) + Send + Sync + 'static>;
pub(crate) type ScrollEventHandler = Arc<dyn Fn(&mut ScrollEvent) + Send + Sync + 'static>;
pub(crate) type SizeChangeEventHandler = Arc<dyn Fn(&mut SizeChangeEvent) + Send + Sync + 'static>;
pub(crate) type InputEventHandler = Arc<dyn Fn(&mut InputEvent) + Send + Sync + 'static>;
pub(crate) type TransitionEndEventHandler =
    Arc<dyn Fn(&mut TransitionEndEvent) + Send + Sync + 'static>;
pub(crate) type AnimationEndEventHandler =
    Arc<dyn Fn(&mut AnimationEndEvent) + Send + Sync + 'static>;
pub(crate) type AnimationIterationEventHandler =
    Arc<dyn Fn(&mut AnimationIterationEvent) + Send + Sync + 'static>;
pub(crate) type SelectionChangeEventHandler =
    Arc<dyn Fn(&mut SelectionChangeEvent) + Send + Sync + 'static>;
pub(crate) type SelectionPressEventHandler =
    Arc<dyn Fn(&mut SelectionPressEvent) + Send + Sync + 'static>;
pub(crate) type SelectionEndEventHandler =
    Arc<dyn Fn(&mut SelectionEndEvent) + Send + Sync + 'static>;
pub(crate) type ResizeEventHandler = Arc<dyn Fn(&mut ResizeEvent) + Send + Sync + 'static>;
pub(crate) type PostFrameEventHandler = Arc<dyn Fn(&mut PostFrameEvent) + Send + Sync + 'static>;
pub(crate) type WindowFocusEventHandler =
    Arc<dyn Fn(&mut WindowFocusEvent) + Send + Sync + 'static>;
pub(crate) type WindowBlurEventHandler = Arc<dyn Fn(&mut WindowBlurEvent) + Send + Sync + 'static>;
pub(crate) type TerminalInfoEventHandler =
    Arc<dyn Fn(&mut TerminalInfoEvent) + Send + Sync + 'static>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TargetedEventKind {
    KeyPress,
    Focus,
    Blur,
    MouseDown,
    MouseUp,
    Click,
    PressOutside,
    HoverOutside,
    PointerMove,
    Drag,
    Wheel,
    Scroll,
    SizeChange,
    Input,
    TransitionEnd,
    AnimationEnd,
    AnimationIteration,
    SelectionPress,
}

/// Registered event listener callback.
#[derive(Clone)]
pub(crate) enum ListenerKind {
    /// Key press listener.
    KeyPress(KeyEventHandler),
    /// Focus listener.
    Focus(FocusEventHandler),
    /// Blur listener.
    Blur(FocusEventHandler),
    /// Mouse down listener.
    MouseDown(MouseEventHandler),
    /// Document-wide mouse down observer, before target listeners.
    MouseDownObserver(MouseEventObserver),
    /// Mouse up listener.
    MouseUp(MouseEventHandler),
    /// Mouse click listener.
    Click(MouseEventHandler),
    /// Listener for a press outside an open focus context.
    PressOutside(PressOutsideEventHandler),
    /// Listener for an unpressed pointer move outside an open focus context.
    HoverOutside(HoverOutsideEventHandler),
    /// Unpressed pointer move listener.
    PointerMove(PointerMoveEventHandler),
    /// Drag listener.
    Drag(DragEventHandler),
    /// Mouse wheel listener.
    Wheel(WheelEventHandler),
    /// Scroll offset change listener.
    Scroll(ScrollEventHandler),
    /// Content size change listener.
    SizeChange(SizeChangeEventHandler),
    /// Input value change listener.
    Input(InputEventHandler),
    /// Transition end listener.
    TransitionEnd(TransitionEndEventHandler),
    /// Animation end listener.
    AnimationEnd(AnimationEndEventHandler),
    /// Animation iteration listener.
    AnimationIteration(AnimationIterationEventHandler),
    /// Selection change listener.
    SelectionChange(SelectionChangeEventHandler),
    /// Selection press listener.
    SelectionPress(SelectionPressEventHandler),
    /// Selection end listener.
    SelectionEnd(SelectionEndEventHandler),
    /// Terminal resize listener.
    Resize(ResizeEventHandler),
    /// Post-frame listener.
    PostFrame(PostFrameEventHandler),
    /// Terminal window focus listener.
    WindowFocus(WindowFocusEventHandler),
    /// Terminal window blur listener.
    WindowBlur(WindowBlurEventHandler),
    /// Terminal info listener.
    TerminalInfo(TerminalInfoEventHandler),
}

/// Registered event listener.
#[derive(Clone)]
pub(crate) struct Listener {
    /// Stable listener id used for removal.
    pub id: u64,
    /// Callback invoked for matching events.
    pub kind: ListenerKind,
}
