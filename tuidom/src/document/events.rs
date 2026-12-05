use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use crate::animation::{AnimationHandle, TransitionProperty};
use crate::document::Document;
use crate::error::{Result, TuidomError};
use crate::event::{
    AnimationEndEvent, AnimationIterationEvent, DragEvent, EventPhase, FocusEvent, HoverEvent,
    InputEvent, KeyEvent, Listener, ListenerHandle, ListenerKind, MouseEvent, PointerMoveEvent,
    PostFrameEvent, PressOutsideEvent, ResizeEvent, ScrollEvent, SelectionChangeEvent,
    SelectionEndEvent, SelectionPressEvent, SizeChangeEvent, TargetedEvent, TargetedEventKind,
    TerminalInfoEvent, TransitionEndEvent, WheelEvent, WindowBlurEvent, WindowFocusEvent,
};
use crate::id::NodeId;
use crate::lock;
use crate::panic::catch_handler_panic;
use crate::terminal::TerminalInfo;

impl Document {
    /// Observe every mouse press before it reaches its target, even when a target listener would
    /// stop propagation. The event cannot be modified. Its target is the node under the pointer,
    /// or the root for empty space; the current target is the document root.
    ///
    /// A press outside an active focus context is still observed, then consumed by that context.
    /// Returns a handle for [`remove_listener`](Self::remove_listener).
    pub fn on_mouse_down_capture<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&MouseEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.mouse_down_capture_listeners,
            ListenerKind::MouseDownCapture(Arc::new(handler)),
        )
    }

    /// Register a key press listener on a node.
    ///
    /// Key events target the focused node when one exists; otherwise they target
    /// the document root. For async work, spawn a task inside the handler.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_key_press<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut KeyEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::KeyPress,
            ListenerKind::KeyPress(Arc::new(handler)),
        )
    }

    /// Register a focus listener on a node.
    ///
    /// Focus events bubble from the node that gained focus through its ancestors.
    /// Use [`FocusEvent::relation`](crate::event::FocusEvent::relation) to distinguish
    /// self focus from descendant focus.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_focus<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut FocusEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Focus,
            ListenerKind::Focus(Arc::new(handler)),
        )
    }

    /// Register a blur listener on a node.
    ///
    /// Blur events bubble from the node that lost focus through its ancestors.
    /// Use [`FocusEvent::relation`](crate::event::FocusEvent::relation) to distinguish
    /// self blur from descendant blur.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_blur<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut FocusEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Blur,
            ListenerKind::Blur(Arc::new(handler)),
        )
    }

    /// Register a mouse down listener on a node.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_mouse_down<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut MouseEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::MouseDown,
            ListenerKind::MouseDown(Arc::new(handler)),
        )
    }

    /// Register a mouse up listener on a node.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_mouse_up<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut MouseEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::MouseUp,
            ListenerKind::MouseUp(Arc::new(handler)),
        )
    }

    /// Register a mouse click listener on a node.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_click<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut MouseEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Click,
            ListenerKind::Click(Arc::new(handler)),
        )
    }

    /// Register a listener for a mouse press outside a node's subtree while that node is the
    /// active focus context.
    ///
    /// Everything outside an open [focus context](Self::push_focus_context) is inert, so the
    /// press reaches nothing there. It is reported here instead, which is how a dropdown or
    /// popover closes when the user clicks elsewhere. Only the innermost context hears it, and
    /// it does not bubble, so a dropdown open over a modal closes without dismissing the modal.
    ///
    /// The event carries the press's position, button, and modifiers. The press is consumed
    /// unless a handler calls [`pass_through`](PressOutsideEvent::pass_through): it starts no
    /// selection drag or scrollbar grab, and its release delivers no mouse up or click, even
    /// once the handler has closed the context and the node under the pointer is no longer
    /// inert. With `pass_through`, a press whose handler closed the context goes on to that
    /// node, so a right press elsewhere can close one context menu and open another.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_press_outside<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut PressOutsideEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::PressOutside,
            ListenerKind::PressOutside(Arc::new(handler)),
        )
    }

    /// Register a listener for an unpressed pointer move that lands outside this node, when the
    /// node is the active focus context.
    ///
    /// The move reaches nothing outside the context, since inert nodes take no hover focus. It
    /// is reported here instead, which is how a menu bar can switch menus as the pointer
    /// crosses its other triggers. Only the innermost context hears it, and it does not bubble.
    /// It fires on every such move, not only when the pointer leaves the context, and a move
    /// with a button held does not count.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_hover_outside<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut HoverEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::HoverOutside,
            ListenerKind::HoverOutside(Arc::new(handler)),
        )
    }

    /// Register a listener for an unpressed pointer move onto `node` or anything inside it.
    ///
    /// It fires on every move to another cell and bubbles from the node under the pointer, so
    /// a list can follow the pointer over its rows without any of them taking focus. It runs
    /// before the move's hover focus. A move with a button held fires none.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_pointer_move<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut PointerMoveEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::PointerMove,
            ListenerKind::PointerMove(Arc::new(handler)),
        )
    }

    /// Register a drag listener on a node.
    ///
    /// A press on the node or anything inside it is taken for dragging by the nearest node on
    /// that path with a drag listener. From the first pointer move with the button held, the
    /// node receives a [`DragPhase::Move`](crate::event::DragPhase::Move) per move and one
    /// [`DragPhase::End`](crate::event::DragPhase::End) on release, wherever the pointer is. A
    /// press that never moves produces no drag events. Drag events go to that node only and do
    /// not bubble.
    ///
    /// Taking the press changes it: it neither clears nor starts a text selection, and once it
    /// has moved its release is not a click. Mouse down and mouse up are still dispatched as usual. A press
    /// on a scrollbar grabs the scrollbar instead.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_drag<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut DragEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Drag,
            ListenerKind::Drag(Arc::new(handler)),
        )
    }

    /// Register a mouse wheel listener on a node.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_wheel<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut WheelEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Wheel,
            ListenerKind::Wheel(Arc::new(handler)),
        )
    }

    /// Register a scroll listener on an overflow container.
    ///
    /// Fires when the node's scroll offset changes — from wheel input and imperative
    /// scrolling alike. Scroll events do not bubble.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_scroll<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut ScrollEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Scroll,
            ListenerKind::Scroll(Arc::new(handler)),
        )
    }

    /// Register a size change listener on a node.
    ///
    /// Fires when the node's content box, inside its border and padding, changes size, and
    /// once on the first layout after the listener is added. That first report goes to every
    /// listener on the node, so adding one repeats the current size to the others. Moving
    /// fires nothing, and the event does not bubble. See [`SizeChangeEvent`].
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_size_change<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut SizeChangeEvent) + Send + Sync + 'static,
    {
        let handle = self.register_targeted_listener(
            node,
            TargetedEventKind::SizeChange,
            ListenerKind::SizeChange(Arc::new(handler)),
        )?;
        lock::mutex(&self.inner.reported_sizes).insert(node, None);
        // The first report comes from a frame, and nothing else may have asked for one.
        self.request_frame();
        Ok(handle)
    }

    /// Register a value change listener on an `Input` node.
    ///
    /// Fires after a key press edits the input's value, and bubbles like the DOM's
    /// `input` — register on a container to observe every input inside it. Only real
    /// changes fire: a keystroke that edits nothing, cursor movement, and programmatic
    /// [`set_input_value`](Self::set_input_value) calls all stay silent. To suppress the
    /// edit itself, call `prevent_default()` on the key press.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_input<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut InputEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::Input,
            ListenerKind::Input(Arc::new(handler)),
        )
    }

    /// Register a transition end listener on a node.
    ///
    /// Fires once a transitioned property settles on its target value, and bubbles
    /// like the DOM's `transitionend` — register on a container to observe all of
    /// its children's transitions. An interrupted transition fires no end event
    /// (its replacement fires its own), and a node removed mid-transition fires none.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_transition_end<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut TransitionEndEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::TransitionEnd,
            ListenerKind::TransitionEnd(Arc::new(handler)),
        )
    }

    /// Register an animation end listener on a node.
    ///
    /// Fires once a keyframe animation runs all its iterations, and bubbles like
    /// the DOM's `animationend`. Until the listeners have run the node shows the
    /// animation's last frame; afterwards the animation is removed and the node
    /// returns to its underlying style, in the same frame as anything the
    /// listeners changed. Hold the final state by setting it as the node's style
    /// from the handler. Cancelled animations and removed nodes fire no end event.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_animation_end<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut AnimationEndEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::AnimationEnd,
            ListenerKind::AnimationEnd(Arc::new(handler)),
        )
    }

    /// Register an animation iteration listener on a node.
    ///
    /// Fires when a keyframe animation crosses an iteration boundary, and bubbles
    /// like the DOM's `animationiteration`. Boundaries crossed within one frame
    /// coalesce into a single event carrying the latest iteration count; the
    /// final boundary is reported through the end event instead.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_animation_iteration<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut AnimationIterationEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::AnimationIteration,
            ListenerKind::AnimationIteration(Arc::new(handler)),
        )
    }

    /// Register a selection change listener.
    ///
    /// Selection is document state, so the event is document-level like resize: it
    /// has no target node and does not bubble. It fires only on actual change —
    /// from drag movement, clearing, and pruning after DOM mutation alike — and
    /// carries the new document-ordered selection.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_selection_change<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut SelectionChangeEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.selection_listeners,
            ListenerKind::SelectionChange(Arc::new(handler)),
        )
    }

    /// Register a listener for presses on selected text in a node's subtree.
    ///
    /// It fires on a press of any button whose cell shows a selected glyph, targeting the
    /// Text node under the pointer and bubbling. It runs after the press's mouse down and
    /// only when nothing claimed the press, and before the selection default action, which
    /// [`prevent_default`](SelectionPressEvent::prevent_default) skips.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_selection_press<F>(&self, node: NodeId, handler: F) -> Result<ListenerHandle>
    where
        F: Fn(&mut SelectionPressEvent) + Send + Sync + 'static,
    {
        self.register_targeted_listener(
            node,
            TargetedEventKind::SelectionPress,
            ListenerKind::SelectionPress(Arc::new(handler)),
        )
    }

    /// Register a selection end listener.
    ///
    /// It fires once when a selection drag over document text is released with text
    /// selected, after the release's mouse up, and carries the selection and the release
    /// position. It is document-level like the selection change. Keyboard extension does
    /// not fire it, since each key press is already a finished change.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_selection_end<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut SelectionEndEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.selection_end_listeners,
            ListenerKind::SelectionEnd(Arc::new(handler)),
        )
    }

    /// Register a terminal resize listener.
    ///
    /// Resize is document-level and does not target or bubble through nodes.
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_resize<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut ResizeEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.resize_listeners,
            ListenerKind::Resize(Arc::new(handler)),
        )
    }

    /// Register a post-frame listener.
    ///
    /// Fires after each frame is rendered, carrying the frame's recorded metrics.
    /// Post-frame is document-level like resize — a frame has no target node, so
    /// the event does not target or bubble through nodes.
    ///
    /// Mutating the DOM from the handler schedules another frame, whose own
    /// post-frame event fires in turn. A handler that mutates on every event keeps
    /// the renderer permanently active; pace the mutations to let it go idle.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_post_frame<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut PostFrameEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.post_frame_listeners,
            ListenerKind::PostFrame(Arc::new(handler)),
        )
    }

    /// Register a listener for the terminal window gaining OS focus.
    ///
    /// Document-level like resize: the window is not a node, so the event has no
    /// target and does not bubble.
    ///
    /// This is the *window*, not the DOM. Gaining window focus does not change
    /// which node is focused, and tuidom deliberately leaves DOM focus and the
    /// focus stack untouched — alt-tabbing away and back returns the user to
    /// exactly the node they left.
    ///
    /// Only fires on terminals that report focus changes. One that does not
    /// simply never sends the event.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_window_focus<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut WindowFocusEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.window_focus_listeners,
            ListenerKind::WindowFocus(Arc::new(handler)),
        )
    }

    /// Register a listener for the terminal window losing OS focus.
    ///
    /// The counterpart to [`on_window_focus`](Self::on_window_focus), with the
    /// same caveats: document-level, no target, and unrelated to DOM focus.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_window_blur<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut WindowBlurEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.window_blur_listeners,
            ListenerKind::WindowBlur(Arc::new(handler)),
        )
    }

    /// Register a listener for what the engine finds out about the terminal.
    ///
    /// Fires once when [`run`](Self::run) has probed the terminal, and again when a resize
    /// changes its pixel size. Document-level like resize: no target, no bubbling.
    ///
    /// Returns a handle that can be passed to [`remove_listener`](Self::remove_listener).
    pub fn on_terminal_info<F>(&self, handler: F) -> ListenerHandle
    where
        F: Fn(&mut TerminalInfoEvent) + Send + Sync + 'static,
    {
        self.register_document_listener(
            &self.inner.terminal_info_listeners,
            ListenerKind::TerminalInfo(Arc::new(handler)),
        )
    }

    /// Store `info` as the terminal's and tell the listeners.
    pub(crate) fn apply_terminal_info(&self, info: TerminalInfo) {
        let images = (self.image_drawing(), self.cell_pixels());
        *lock::mutex(&self.inner.terminal_info) = Some(info.clone());
        if (self.image_drawing(), self.cell_pixels()) != images {
            self.request_frame();
        }
        let listeners = lock::mutex(&self.inner.terminal_info_listeners).clone();
        let mut event = TerminalInfoEvent { info };
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::TerminalInfo(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_window_focus(&self) {
        let listeners = lock::mutex(&self.inner.window_focus_listeners).clone();
        let mut event = WindowFocusEvent;
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::WindowFocus(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_window_blur(&self) {
        let listeners = lock::mutex(&self.inner.window_blur_listeners).clone();
        let mut event = WindowBlurEvent;
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::WindowBlur(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    fn register_targeted_listener(
        &self,
        node: NodeId,
        event_kind: TargetedEventKind,
        kind: ListenerKind,
    ) -> Result<ListenerHandle> {
        if !self.inner.nodes.contains_key(&node) {
            return Err(TuidomError::NodeNotFound { id: node });
        }

        let handle = self.next_listener_handle();
        lock::mutex(&self.inner.targeted_listeners)
            .entry((node, event_kind))
            .or_default()
            .push(Listener {
                id: handle.id,
                kind,
            });
        Ok(handle)
    }

    fn register_document_listener(
        &self,
        store: &Mutex<Vec<Listener>>,
        kind: ListenerKind,
    ) -> ListenerHandle {
        let handle = self.next_listener_handle();
        lock::mutex(store).push(Listener {
            id: handle.id,
            kind,
        });
        handle
    }

    fn next_listener_handle(&self) -> ListenerHandle {
        let id = self.inner.next_listener_id.fetch_add(1, Ordering::Relaxed);
        ListenerHandle::new(self.inner.document_id, id)
    }

    /// Remove an event listener.
    ///
    /// Returns `true` if a listener was removed, or `false` if the handle was
    /// unknown or had already been removed.
    pub fn remove_listener(&self, handle: ListenerHandle) -> bool {
        if handle.document_id != self.inner.document_id {
            return false;
        }

        let mut removed = false;

        {
            let mut targeted = lock::mutex(&self.inner.targeted_listeners);
            for listeners in targeted.values_mut() {
                let old_len = listeners.len();
                listeners.retain(|listener| listener.id != handle.id);
                removed |= listeners.len() != old_len;
            }
            targeted.retain(|_, listeners| !listeners.is_empty());
            lock::mutex(&self.inner.reported_sizes)
                .retain(|node, _| targeted.contains_key(&(*node, TargetedEventKind::SizeChange)));
        }

        for store in [
            &self.inner.mouse_down_capture_listeners,
            &self.inner.resize_listeners,
            &self.inner.post_frame_listeners,
            &self.inner.selection_listeners,
            &self.inner.selection_end_listeners,
            &self.inner.window_focus_listeners,
            &self.inner.window_blur_listeners,
            &self.inner.terminal_info_listeners,
        ] {
            let mut listeners = lock::mutex(store);
            let old_len = listeners.len();
            listeners.retain(|listener| listener.id != handle.id);
            removed |= listeners.len() != old_len;
        }

        removed
    }

    /// Dispatch a key press from the current keyboard target.
    pub(crate) fn dispatch_key_press(&self, mut event: KeyEvent) {
        // With nothing focused, keys start at the active focus context rather than the
        // document root. Falling back to the root would dispatch from *outside* an open
        // modal-like context, so the context's own handlers — Escape to close, say — would
        // never see the key that was pressed while it was on screen.
        let target = self
            .focused()
            .unwrap_or_else(|| self.active_focus_context());
        event.edits_input = self.input_takes_key(event.code, event.modifiers);
        self.dispatch_key_press_to(target, &mut event);
        // Four defaults in precedence order. The two text ones come first and can claim
        // the key outright: a focused input consumes its own editing keys, so Home and
        // PageDown reach a container only when the keyboard is not in an input, and
        // shift-extension of a document selection is claimed before shift can mean
        // anything else. Scrolling runs last, so an established focus binding still wins
        // if a downstream rebinding makes the two sets overlap.
        if !event.default_prevented()
            && !self.apply_input_default_action(event.code, event.modifiers)
            && !self.apply_selection_default_action(event.code, event.modifiers)
        {
            self.apply_focus_default_action(event.code, event.modifiers);
            self.apply_scroll_default_action(event.code, event.modifiers);
        }
    }

    pub(crate) fn dispatch_key_press_to(&self, target: NodeId, event: &mut KeyEvent) {
        self.dispatch_targeted_event(target, event, TargetedEventKind::KeyPress, |kind, event| {
            if let ListenerKind::KeyPress(handler) = kind {
                handler(event);
            }
        });
    }

    pub(crate) fn dispatch_focus_to(&self, target: NodeId) {
        let mut event = FocusEvent::new();
        self.dispatch_targeted_event(
            target,
            &mut event,
            TargetedEventKind::Focus,
            |kind, event| {
                if let ListenerKind::Focus(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    pub(crate) fn dispatch_blur_to(&self, target: NodeId) {
        let mut event = FocusEvent::new();
        self.dispatch_targeted_event(
            target,
            &mut event,
            TargetedEventKind::Blur,
            |kind, event| {
                if let ListenerKind::Blur(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    pub(crate) fn dispatch_mouse_down_to(&self, target: NodeId, event: &mut MouseEvent) {
        self.dispatch_targeted_event(
            target,
            event,
            TargetedEventKind::MouseDown,
            |kind, event| {
                if let ListenerKind::MouseDown(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    pub(crate) fn dispatch_mouse_down_capture_to(&self, target: NodeId, event: &mut MouseEvent) {
        let listeners = lock::mutex(&self.inner.mouse_down_capture_listeners).clone();
        if listeners.is_empty() {
            return;
        }
        event.set_dispatch_state(target, self.root(), EventPhase::Capture);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::MouseDownCapture(handler) = &listener.kind {
                    handler(event);
                }
            });
            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_selection_press_to(
        &self,
        target: NodeId,
        event: &mut SelectionPressEvent,
    ) {
        self.dispatch_targeted_event(
            target,
            event,
            TargetedEventKind::SelectionPress,
            |kind, event| {
                if let ListenerKind::SelectionPress(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    pub(crate) fn dispatch_mouse_up_to(&self, target: NodeId, event: &mut MouseEvent) {
        self.dispatch_targeted_event(target, event, TargetedEventKind::MouseUp, |kind, event| {
            if let ListenerKind::MouseUp(handler) = kind {
                handler(event);
            }
        });
    }

    pub(crate) fn dispatch_click_to(&self, target: NodeId, event: &mut MouseEvent) {
        self.dispatch_targeted_event(target, event, TargetedEventKind::Click, |kind, event| {
            if let ListenerKind::Click(handler) = kind {
                handler(event);
            }
        });
    }

    /// Dispatch a press outside the active focus context to the context node, target phase
    /// only.
    pub(crate) fn dispatch_press_outside(&self, event: &mut PressOutsideEvent) {
        let context = self.active_focus_context();
        let listeners = lock::mutex(&self.inner.targeted_listeners)
            .get(&(context, TargetedEventKind::PressOutside))
            .cloned()
            .unwrap_or_default();

        event.set_dispatch_state(context, context, EventPhase::Target);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::PressOutside(handler) = &listener.kind {
                    handler(event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_hover_outside(&self, event: &mut HoverEvent) {
        let context = self.active_focus_context();
        let listeners = lock::mutex(&self.inner.targeted_listeners)
            .get(&(context, TargetedEventKind::HoverOutside))
            .cloned()
            .unwrap_or_default();

        event.set_dispatch_state(context, context, EventPhase::Target);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::HoverOutside(handler) = &listener.kind {
                    handler(event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    /// The nearest node from `target` up whose listeners include a drag listener.
    pub(crate) fn drag_listener_for(&self, target: NodeId) -> Option<NodeId> {
        let path = self.event_path(target);
        let listeners = lock::mutex(&self.inner.targeted_listeners);
        path.into_iter().find(|node| {
            listeners
                .get(&(*node, TargetedEventKind::Drag))
                .is_some_and(|registered| !registered.is_empty())
        })
    }

    /// Dispatch a drag event to the node that took the drag, target phase only.
    pub(crate) fn dispatch_drag_to(&self, node: NodeId, event: &mut DragEvent) {
        let listeners = lock::mutex(&self.inner.targeted_listeners)
            .get(&(node, TargetedEventKind::Drag))
            .cloned()
            .unwrap_or_default();

        event.set_dispatch_state(node, node, EventPhase::Target);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::Drag(handler) = &listener.kind {
                    handler(event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_pointer_move_to(&self, target: NodeId, event: &mut PointerMoveEvent) {
        self.dispatch_targeted_event(
            target,
            event,
            TargetedEventKind::PointerMove,
            |kind, event| {
                if let ListenerKind::PointerMove(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    pub(crate) fn dispatch_wheel_to(&self, target: NodeId, event: &mut WheelEvent) {
        self.dispatch_targeted_event(target, event, TargetedEventKind::Wheel, |kind, event| {
            if let ListenerKind::Wheel(handler) = kind {
                handler(event);
            }
        });
    }

    /// Dispatch an input value change, target phase then bubbling.
    ///
    /// Unlike scroll it bubbles, so a form-shaped container can observe every field inside
    /// it, and unlike the animation events it is not exempt from the disabled/inert
    /// swallow. It needs no exemption: the value is only edited by the key default action,
    /// which runs on the focused node, and a node cannot be focused while blocked —
    /// disabling a subtree blurs the focus inside it, and `focused()` is scoped to the
    /// active focus context, so an inert node is never returned either.
    pub(crate) fn dispatch_input_to(&self, target: NodeId, event: &mut InputEvent) {
        self.dispatch_targeted_event(target, event, TargetedEventKind::Input, |kind, event| {
            if let ListenerKind::Input(handler) = kind {
                handler(event);
            }
        });
    }

    /// Dispatch a scroll event on the container whose offset changed, target phase only.
    ///
    /// Scroll does not bubble — it is high-frequency and ancestors rarely care — and it
    /// is not swallowed by inert or disabled state: like focus and blur, it reports a
    /// change the engine has already made.
    pub(crate) fn dispatch_scroll_to(&self, target: NodeId, event: &mut ScrollEvent) {
        let listeners = lock::mutex(&self.inner.targeted_listeners)
            .get(&(target, TargetedEventKind::Scroll))
            .cloned()
            .unwrap_or_default();
        if listeners.is_empty() {
            return;
        }

        event.set_dispatch_state(target, target, EventPhase::Target);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::Scroll(handler) = &listener.kind {
                    handler(event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_size_change_to(&self, target: NodeId, width: u16, height: u16) {
        let listeners = lock::mutex(&self.inner.targeted_listeners)
            .get(&(target, TargetedEventKind::SizeChange))
            .cloned()
            .unwrap_or_default();
        let mut event = SizeChangeEvent::new(width, height);
        event.set_dispatch_state(target, target, EventPhase::Target);
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::SizeChange(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    /// Dispatch a transition end event from the node whose transition finished.
    pub(crate) fn dispatch_transition_end_to(&self, target: NodeId, property: TransitionProperty) {
        let mut event = TransitionEndEvent::new(property);
        self.dispatch_targeted_event(
            target,
            &mut event,
            TargetedEventKind::TransitionEnd,
            |kind, event| {
                if let ListenerKind::TransitionEnd(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    /// Dispatch an animation end event from the node whose animation finished.
    pub(crate) fn dispatch_animation_end_to(&self, target: NodeId, handle: AnimationHandle) {
        let mut event = AnimationEndEvent::new(handle);
        self.dispatch_targeted_event(
            target,
            &mut event,
            TargetedEventKind::AnimationEnd,
            |kind, event| {
                if let ListenerKind::AnimationEnd(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    /// Dispatch an animation iteration event from the animated node.
    pub(crate) fn dispatch_animation_iteration_to(
        &self,
        target: NodeId,
        handle: AnimationHandle,
        iteration: u64,
    ) {
        let mut event = AnimationIterationEvent::new(handle, iteration);
        self.dispatch_targeted_event(
            target,
            &mut event,
            TargetedEventKind::AnimationIteration,
            |kind, event| {
                if let ListenerKind::AnimationIteration(handler) = kind {
                    handler(event);
                }
            },
        );
    }

    /// Build the post-frame event for the frame that was just recorded.
    ///
    /// Returns `None` when no post-frame listener is registered or no frame has
    /// been recorded yet, so frames without an audience skip the event queue
    /// entirely.
    pub(crate) fn pending_post_frame_event(&self) -> Option<PostFrameEvent> {
        if lock::mutex(&self.inner.post_frame_listeners).is_empty() {
            return None;
        }

        let snapshot = lock::mutex(&self.inner.performance).snapshot();
        Some(PostFrameEvent {
            metrics: snapshot.latest?,
            fps: snapshot.fps,
        })
    }

    pub(crate) fn dispatch_post_frame(&self, event: &mut PostFrameEvent) {
        let listeners = lock::mutex(&self.inner.post_frame_listeners).clone();
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::PostFrame(handler) = &listener.kind {
                    handler(event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_selection_change(&self, mut event: SelectionChangeEvent) {
        let listeners = lock::mutex(&self.inner.selection_listeners).clone();
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::SelectionChange(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_selection_end(&self, mut event: SelectionEndEvent) {
        let listeners = lock::mutex(&self.inner.selection_end_listeners).clone();
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::SelectionEnd(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    pub(crate) fn dispatch_resize(&self, mut event: ResizeEvent) {
        let listeners = lock::mutex(&self.inner.resize_listeners).clone();
        for listener in listeners {
            let panicked = catch_handler_panic(|| {
                if let ListenerKind::Resize(handler) = &listener.kind {
                    handler(&mut event);
                }
            });

            if panicked {
                tracing::error!("event listener {} panicked", listener.id);
            }
        }
    }

    fn dispatch_targeted_event<E>(
        &self,
        target: NodeId,
        event: &mut E,
        event_kind: TargetedEventKind,
        invoke: impl Fn(&ListenerKind, &mut E),
    ) where
        E: TargetedEvent,
    {
        let _span =
            tracing::debug_span!("dispatch", kind = ?event_kind, target = ?target).entered();

        // A disabled or inert node swallows input instead of letting it bubble to an
        // interactive ancestor, matching how disabled controls behave in HTML.
        //
        // Focus, blur, and the animation events are exempt: they report a change the
        // engine has already made — a node losing focus is often losing it *because*
        // it just became disabled or inert, and a transition or animation finishes
        // regardless of either. Swallowing those would hide the change from the
        // handler that exists to observe it.
        let is_input = !matches!(
            event_kind,
            TargetedEventKind::Focus
                | TargetedEventKind::Blur
                | TargetedEventKind::TransitionEnd
                | TargetedEventKind::AnimationEnd
                | TargetedEventKind::AnimationIteration
        );
        if is_input && self.blocks_interaction(target) {
            return;
        }

        let path = self.event_path(target);
        if path.is_empty() {
            return;
        }

        let listener_snapshots = {
            let listeners = lock::mutex(&self.inner.targeted_listeners);
            path.iter()
                .map(|node| {
                    (
                        *node,
                        listeners
                            .get(&(*node, event_kind))
                            .cloned()
                            .unwrap_or_default(),
                    )
                })
                .collect::<Vec<_>>()
        };

        for (index, (current_target, listeners)) in listener_snapshots.into_iter().enumerate() {
            let phase = if index == 0 {
                EventPhase::Target
            } else {
                EventPhase::Bubble
            };
            event.set_dispatch_state(target, current_target, phase);

            for listener in listeners {
                let panicked = catch_handler_panic(|| {
                    invoke(&listener.kind, event);
                });

                if panicked {
                    tracing::error!("event listener {} panicked", listener.id);
                }
            }

            if event.propagation_stopped() {
                break;
            }
        }
    }

    pub(super) fn event_path(&self, target: NodeId) -> Vec<NodeId> {
        if !self.inner.nodes.contains_key(&target) {
            return Vec::new();
        }

        let mut path = vec![target];
        let mut current = target;
        while let Some(parent) = self.get_parent(current) {
            path.push(parent);
            current = parent;
        }
        path
    }
}
