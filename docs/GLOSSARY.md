# Glossary

Terms and concepts used throughout the tuidom codebase. Entries define; the guides in this
directory explain — see [`README.md`](README.md) for how the two divide.

## Core Concepts

*Explained in [architecture](architecture.md).*

**Node** — Any item in the DOM tree (Box, Text, Input, Frames, Canvas, Image). We don't use "element" — just "node".

**NodeId** — Lightweight, `Copy` integer handle referencing a node in one document's arena. See [the document model](architecture.md#the-document-model).

**Document** — The owner and public API surface; wraps `Arc<DocumentInner>`. See [the document model](architecture.md#the-document-model).

**Root Node** — The permanent top-level Box created by `Document::new()`, and the entry point for layout, paint, and document-level dispatch. See [the root node](architecture.md#the-root-node).

**DocumentInner** — Internal state behind the `Arc`: the arena, caches, listener and animation state, layout snapshot, and lifecycle flags. See [where state lives](architecture.md#where-state-lives).

**Arena** — The document's node storage, a `DashMap` from `NodeId` to `NodeData`. Single source of truth for all nodes. See [where state lives](architecture.md#where-state-lives).

**NodeData** — A node's stored representation: kind, parent, children, attributes, style, and cached resolved style. Computed layout is *not* here — see [layout is published, not stored](architecture.md#layout-is-published-not-stored).

## Layout & Positioning

*Flex, sizing, and positioning are explained in [layout](layout.md); the scrolling entries
in [scrolling](scrolling.md), and stacking in [rendering](rendering.md).*

**Layout Snapshot** — The document-level map of latest computed layout by `NodeId`: each node's rectangle plus its maximum scroll per axis, from one taffy pass. See [layout is published, not stored](architecture.md#layout-is-published-not-stored) and [reading computed layout](layout.md#reading-computed-layout).

**Overflow** — Per-axis property for content exceeding a node's box: `Visible`, `Scroll`, or `Clip`. A `Scroll`/`Clip` axis also drops the content-size floor in layout. See [making something scroll](scrolling.md#making-something-scroll).

**Scroll Offset** — How far a scroll container's content is shifted, in cells. Runtime state like focus, not style. An Input moves its own to follow its cursor, whatever its overflow. See [scroll offset is runtime state](scrolling.md#scroll-offset-is-runtime-state) and [an Input scrolls itself](scrolling.md#an-input-scrolls-itself).

**Scrollport** — The padding box of a scrolling or clipping node, bounding its descendants' painting and hit-testing per clipped axis. See [the scrollport](scrolling.md#the-scrollport).

**Scroll Request** — An offset `scroll_to` had to clamp short, asked for again by the next frame's layout against the range it measures. Lasts one frame; any other scroll of the node cancels it. See [scrolling to content not laid out yet](scrolling.md#scrolling-to-content-not-laid-out-yet).

**Follow End** — `scroll_follow_end: true`, which moves a vertical offset at the end of its range to the new end when a relayout grows the content. Scrolling away stops it; scrolling back starts it again. See [following the end](scrolling.md#following-the-end).

**Scroll Anchor** — `scroll_anchor: true`, which keeps the first child on screen at the same row across a relayout, so content inserted or grown above the view does not move it. Holds nothing at offset zero; follow end at its end wins. See [keeping place when content changes above](scrolling.md#keeping-place-when-content-changes-above).

**Scroll Chaining** — Wheel routing to the nearest ancestor scrollable on the wheel's axis that can still move in its direction. Keyboard scrolling routes by the same rule. See [wheel routing and chaining](scrolling.md#wheel-routing-and-chaining).

**ScrollKeys** — Keyboard bindings for the document's scroll default actions, shaped like `FocusKeys`. Binds no arrows by default, since those are focus navigation. See [keyboard scrolling](scrolling.md#keyboard-scrolling).

**Stacking Context** — Marker set with `stacking_context: true`, making a node eligible to trap focus. Paint isolation is already universal, so that eligibility is all it grants. See [stacking contexts](rendering.md#stacking-contexts).

**z-index** — Integer paint-order value for sibling subtrees; DOM order breaks ties. A descendant's value cannot escape its parent subtree. See [paint order](rendering.md#paint-order).

**Position::Flow** — Default positioning mode. Node participates in normal flex layout. See [positioning](layout.md#positioning).

**Position::Absolute** — Node removed from flow and offset by signed cells from its parent's box origin. See [positioning](layout.md#positioning).

**Position::Anchored** — Node removed from flow and placed against where another node, its anchor, is drawn, by lining up one edge per axis. Left out of the frame while the anchor is not on screen. See [anchored positioning](layout.md#anchored-positioning).

**Position::Adaptive** — Anchored placement against a node or screen cell that can mirror an axis when the other side shows more content, and optionally shift across the screen. See [adaptive placement](layout.md#adaptive-placement).

## Virtualization

*Explained in [virtualization](virtualization.md).*

**Virtualization** — Materializing only the visible window of a large collection. Unlike culling, which is paint-only, it decides what exists in the DOM at all. The engine provides the math; downstream owns every node. See [when you actually need it](virtualization.md#when-you-actually-need-it).

**Spacer** — An empty Box holding open the space of every unmaterialized item on one side of the window, so the container's measured content size stays the true total. Must set `flex_shrink(0.0)`. See [the spacer pattern](virtualization.md#the-spacer-pattern).

**Window** — The item range a virtualized collection should have in the DOM, plus the two spacer extents standing in for everything else. See [uniform items](virtualization.md#uniform-items).

**Overscan** — Items materialized beyond each edge of the visible range, measured in items rather than cells. See [uniform items](virtualization.md#uniform-items).

**Stride** — Cells from one item's start to the next: its extent plus any flex gap. Virtualized items must not flex. See [uniform items](virtualization.md#uniform-items).

**Measurement Cache** — Extents for variably sized items, mixing an estimate with recorded measurements over a Fenwick tree so queries stay logarithmic. One axis. See [variable-sized items](virtualization.md#variable-sized-items).

**Anchoring** — Absorbing a measurement's extent change into the scroll offset when the measured item is above the viewport, so on-screen content stays visually pinned. See [anchoring](virtualization.md#anchoring).

## Styling

*Explained in [styling](styling.md); the flex and centering entries in [layout](layout.md).*

**Style** — A node's user-provided style, holding a `StyleValue<T>` per property. See [style is a struct, not a builder](styling.md#style-is-a-struct-not-a-builder).

**`style!`** — Macro building a plain `Style` from a property list, with sugar chosen by each property's type. Lives in `tuidom-macros` and needs no framework layer. See [the `style!` macro](styling.md#the-style-macro).

**StyleValue** — A property's three states: `Unset` (use the default), `Set(v)`, or `Inherit` (take the parent's resolved value). See [three states per property](styling.md#three-states-per-property-stylevalue).

**ResolvedStyle** — A `Style` with every value collapsed to a concrete one: inheritance walked, defaults applied, colors still in OKLCH. See [what the engine actually uses](styling.md#resolvedstyle-what-the-engine-actually-uses).

**PseudoState** — An extra style merged on top of a node's base style: focused, active, or disabled, in that order. See [pseudo-states](styling.md#pseudo-states).

**Active** — The node currently being pressed. See [active](styling.md#active).

**Disabled** — State that blocks interaction across a whole subtree, and is inherited as *effectively disabled* by descendants. See [disabled](styling.md#disabled).

**Centered** — Result of a centering helper: `Even(offset)`, or `Uneven { low, high }` when terminal cells make exact centering impossible. See [centering in discrete cells](layout.md#centering-in-discrete-cells).

**EdgeInsets** — Terminal-cell spacing for a node's top, right, bottom, and left edges; used by `padding` and `margin`. See [cells are not square](layout.md#cells-are-not-square).

**Border** — A node's frame: one `BorderCharset` plus the `Sides` it is drawn on. Occupies real cells. See [borders](styling.md#borders).

**BorderCharset** — The eight characters that draw a box — four edges, four corners. `single`, `double`, `rounded`, `thick`, and `ascii` are named constructors over it. See [borders](styling.md#borders).

**Sides** — Which sides of a node an edge treatment is drawn on. Presence, not width. See [sides are presence, not width](styling.md#sides-are-presence-not-width).

**Half-Block Edge** — A node's fill ending halfway into its outermost row or column, drawn with `▀▄▌▐` or `▗▖▝▘`. Not a border: it frames nothing and costs no layout. See [half-block edges](styling.md#half-block-edges).

**Background Clip** — `background_clip: BackgroundClip`, whether a node's fill and half-block edges reach its outer edge (`BorderBox`, the default) or only its padding box (`PaddingBox`), leaving the border's cells as painted beneath. See [background clip](styling.md#background-clip).

**Span** — A piece of a Text node's content and the `SpanStyle` it is drawn in, set with `set_text_spans`. The spans' text joined is the content; their colors are evaluated at the node when it is painted, so they follow its color variables. See [text in several styles](styling.md#text-in-several-styles).

**Text Wrap** — `text_wrap: Wrap`, which breaks a Text node's or multiline Input's lines into rows at its width: after a run of whitespace, else between graphemes. Off by default; a single-line Input ignores it. See [wrapping text](styling.md#wrapping-text).

**FlexDirection** — Main-axis direction for a flex container: row, column, or their reverse variants. See [flex containers](layout.md#flex-containers).

**FlexGap** — Spacing between flex children and flex lines. `row` is vertical, `column` is horizontal. See [flex containers](layout.md#flex-containers).

**AlignSelf** — Cross-axis alignment override for one flex item; a type alias for `AlignItems`. See [alignment](layout.md#alignment).

**FlexWrap** — `NoWrap`, `Wrap`, or `WrapReverse`, which stacks wrapped lines in reverse cross-axis order. See [alignment](layout.md#alignment).

**AlignContent** — Cross-axis alignment for wrapped flex lines. See [alignment](layout.md#alignment).

**Custom Style Property** — Raw string metadata on a `Style`. Does not inherit, resolve, or affect rendering. See [metadata that does nothing](styling.md#metadata-that-does-nothing).

**Attribute** — Raw string key/value metadata on a node; keys cannot be empty. See [metadata that does nothing](styling.md#metadata-that-does-nothing).

## Colors

*Explained in [colors](colors.md).*

**OKLCH** — Perceptually uniform color space (Lightness, Chroma, Hue, Alpha), used for every color operation. See [OKLCH, and why not RGB](colors.md#oklch-and-why-not-rgb).

**Color** — A color as written in a `Style`: an expression, not a value. It may name a variable or refer to the node it is used on. See [a `Color` is an expression](colors.md#a-color-is-an-expression).

**ResolvedColor** — What a `Color` evaluates to during resolution: a concrete OKLCH color with canonical hue. See [a `Color` is an expression](colors.md#a-color-is-an-expression).

**Color Variable** — A named color (`Color::var("--primary")`) declared on the document or a node, in scope for that node's descendants. See [color variables](colors.md#color-variables).

**Color Derivation** — A computed color, such as `Color::var("--primary").darken(0.1)`, or a readable one picked by contrast, such as `Color::CurrentBg.contrast()`. See [derivations](colors.md#derivations).

**CurrentBg / CurrentFg** — Color references resolving relative to the node they are used on, under a fixed resolution order. See [`CurrentBg` and `CurrentFg`](colors.md#currentbg-and-currentfg).

**Effective Background** — The background a node visually sits on; what `CurrentBg` resolves to, and never absent. See [effective background](colors.md#effective-background).

**Terminal Background** — The terminal background the document *assumes*: declared, since not every terminal reports its own, and the engine never substitutes the one it does report. Never painted. See [terminal background is an assumption](colors.md#terminal-background-is-an-assumption).

**Default Foreground** — The color of every node whose `color` is unset, set with `doc.set_default_color`. An expression evaluated at each node, so a default of `Color::var(..)` follows the nearest declaration. See [the default foreground](colors.md#the-default-foreground).

**Opacity** — A node's alpha scale, applied to its whole subtree: each node paints with its own opacity multiplied by every ancestor's. See [opacity](colors.md#opacity).

**Rgb** — Final color format sent to the terminal, converted from OKLCH at render time. See [Rgb, and when conversion happens](colors.md#rgb-and-when-conversion-happens).

## Events

*Explained in [events](events.md).*

**Event** — Input or system notification dispatched to handlers. Carries event-specific data and, for targeted events, propagation state. See [two kinds of event](events.md#two-kinds-of-event).

**Listener** — A user-provided handler. `Fn + Send + Sync + 'static`, synchronous, and caught on panic. See [listener handles](events.md#listener-handles).

**ListenerHandle** — Opaque, document-scoped handle for removing a registered listener. See [listener handles](events.md#listener-handles).

**Propagation** — Event flow through the tree: target phase, then bubble phase rootward. There is no capture phase. See [propagation](events.md#propagation).

**Motion** — A cursor movement an Input binding asks for — by grapheme, word, line, page, or to a line's or the value's end — named apart from the key that asked, so shift extends the selection over any of them. See [input editing](focus-and-selection.md#editing-an-input-from-the-keyboard).

**Goal Column** — The display column a run of vertical motion in an Input holds onto, so moving through a shorter line does not walk the cursor leftward. See [input editing](focus-and-selection.md#editing-an-input-from-the-keyboard).

**KeyModifiers** — Shift, control, and alt held during a key or mouse event. Super, hyper, and meta are dropped at conversion, since terminals report them only under the kitty keyboard protocol. See [modifiers](events.md#modifiers).

**Event Loop** — The async runtime waiting on terminal events, document notifications, animation state, and shutdown. See [how a frame happens](architecture.md#how-a-frame-happens).

**Input Event** — An `Input` node's value changed, reported by `on_input` after the key press default action that edited it. Targets the input and bubbles. See [events that report what the engine did](events.md#events-that-report-what-the-engine-did).

**Drag** — A press taken by the nearest node with an `on_drag` listener, which then receives every held pointer move and the release, wherever the pointer goes. Starts at the first move; leaves the selection alone and ends in no click. See [dragging](events.md#dragging).

**Pointer Move** — An unpressed pointer move onto a cell, reported by `on_pointer_move` at the node under the pointer and bubbling, before the move's hover focus. For following the pointer without taking focus. See [pointer moves](events.md#pointer-moves).

**Size Change Event** — A node's content box changed size, reported by `on_size_change` after the layout that changed it, and once on the first layout after a listener is added. Moves alone fire nothing. Does not bubble. See [events that report what the engine did](events.md#events-that-report-what-the-engine-did).

**Post-Frame Event** — Document-level notification that a frame finished, carrying its metrics. See [post-frame](events.md#post-frame).

**Window Focus** — Whether the *terminal window* holds OS focus, not DOM focus. Stored by the document and read with `window_focused()`; never moves the focused node, but changes how the cursor is drawn. See [window focus](events.md#window-focus).

**Input Coalescing** — Collapsing runs of pointer movement, resize and terminal info in an already-queued batch, never across other input; the queue's only bound, since it applies no backpressure. See [input coalescing](events.md#input-coalescing).

**Panic Restore** — The process-wide panic hook that restores terminal modes before a crash reaches the user, chaining to the previously installed hook. Never used for caught callback panics. See [panics and terminal restore](events.md#panics-and-terminal-restore).

**Bell** — `doc.bell()`, emitted as `\x07` by the next flush rather than written when called. Coalesced, and schedules a frame. See [the bell](events.md#the-bell).

## Focus & Selection

*Explained in [focus and selection](focus-and-selection.md).*

**Focus Context** — A subtree that traps focus, opened on a stacking context with `push_focus_context`. Scopes `focused()`, tab order, and navigation; everything outside is inert. Traps nothing while its node is hidden. See [focus contexts](focus-and-selection.md#focus-contexts).

**Focus Stack** — The stack of open contexts, innermost last, each remembering its own focused node so a pop restores focus. See [the focus stack](focus-and-selection.md#the-focus-stack).

**Inert** — State that blocks interaction outside the active focus context. Unlike disabled, it merges no style. See [inert versus disabled](focus-and-selection.md#inert-versus-disabled).

**Press Outside** — A mouse down landing outside the active focus context, reported on the context node by `on_press_outside` since the inert node it hit swallows it. Consumed with its release unless a handler calls `pass_through` and the context has closed. See [a press outside the context](focus-and-selection.md#a-press-outside-the-context).

**Hover Outside** — An unpressed pointer move landing outside the active focus context, reported on the context node by `on_hover_outside` since inert nodes take no hover focus. Fires on every such move. See [a hover outside the context](focus-and-selection.md#a-hover-outside-the-context).

**Tab Stop** — A focusable node Tab and Shift-Tab stop on, which every focusable node is unless `set_tab_stop(node, false)` says otherwise. A focusable scroll container with a stop inside is passed over. A node that is not one still takes focus from the pointer, the arrows and code. See [keyboard navigation](focus-and-selection.md#keyboard-navigation).

**Spatial Navigation** — Arrow key focus movement by visual edge-to-edge distance rather than DOM order, reaching nodes scrolled out of a scroll container too. See [keyboard navigation](focus-and-selection.md#keyboard-navigation).

**Selection Boundary** — A container marked `selection_boundary: true`, confining a drag to the boundary it started in. An Input is an implicit one. See [selection boundaries](focus-and-selection.md#selection-boundaries).

**Selectable** — Style marking a subtree's text as selectable or not. `false` starts no selection on a press there and leaves the text out of any selection. Checked on ancestors, not inherited. See [text that cannot be selected](focus-and-selection.md#text-that-cannot-be-selected).

**SelectionPoint** — A position in a selection: a Text node plus a grapheme-aligned byte offset. Content-addressed, so scrolling never invalidates it. See [`SelectionPoint` is content-addressed](focus-and-selection.md#selectionpoint-is-content-addressed).

**Selection End** — A document selection drag released with text selected, reported once by `on_selection_end` with the selection and the release cell. Document-level; keyboard extension and Input drags fire none. See [acting on a finished selection](focus-and-selection.md#acting-on-a-finished-selection).

**Selection Press** — A press of any button on a cell painted as selected, reported by `on_selection_press` on the Text node under the pointer and bubbling. Its default action is the left press's clear-and-drag, which `prevent_default()` skips. See [pressing on the selection](focus-and-selection.md#pressing-on-the-selection).

**Clipboard Write** — `doc.copy_to_clipboard(text)`, sent as OSC 52 by the next flush like the bell; the last call before a flush wins. The engine writes the clipboard and never reads it. See [copying to the clipboard](focus-and-selection.md#copying-to-the-clipboard).

**Copy on Select** — `doc.set_copy_on_select(true)`, copying the document selection to the clipboard when a selection drag is released, after the selection end listeners. Off by default; drags inside an Input are not copied. `App::copy_on_select` turns it on. See [copying to the clipboard](focus-and-selection.md#copying-to-the-clipboard).

**Selection Colors** — `selection_bg` / `selection_fg`; unset means reverse video. See [selection colors](focus-and-selection.md#selection-colors).

## Animation

*Explained in [animation](animation.md).*

**Transition** — Property animation triggered by a change in a node's *merged* resolved value, so explicit style changes and pseudo-state changes animate alike. One per node/property pair. See [transitions](animation.md#transitions).

**Keyframe Animation** — Multi-step animation started with `doc.animate`: typed values at percentages, played for an iteration count in a direction. See [keyframe animations](animation.md#keyframe-animations).

**Frames Node** — Node type cycling through text content on a timer, each frame plain or in spans. The current frame is a function of elapsed time, not stored state. See [frames nodes](animation.md#frames-nodes).

**AnimatableProperty** — Typed keyframe value, one variant per animatable property. A non-animatable property is unrepresentable. See [typed values](animation.md#typed-values).

**Easing** — Interpolation curve: `Linear`, `EaseIn`, `EaseOut`, `EaseInOut`, and CSS-style `CubicBezier(x1, y1, x2, y2)`. See [easing](animation.md#easing).

**Animation Tick** — The pacing of animation-driven frames, ~60fps by default, existing only while something animates. See [the animation tick](animation.md#the-animation-tick).

## Rendering

*Explained in [rendering](rendering.md); the scrollbar entries in [scrolling](scrolling.md).*

**Cell** — A single terminal cell position: display content, fg/bg colors, and attributes. Crate-private; `ScreenCell` is the public view. See [the grid](rendering.md#the-grid).

**CellAttrs** — The bold/italic/underline state carried by a cell's glyph, packed on the cell rather than kept separate as on `Style`. See [the grid](rendering.md#the-grid).

**CellContent** — What a cell holds: empty space, a grapheme glyph, or a wide-glyph continuation marker. See [the grid](rendering.md#the-grid).

**WideContinuation** — Marker for the second cell of a width-2 glyph. Never printed directly; the glyph head prints the character. See [the grid](rendering.md#the-grid).

**Grid** — The 2D buffer of cells a frame is painted into, carrying the active clip. See [the grid](rendering.md#the-grid).

**Canvas** — A node showing cells the app draws, held as a buffer the app pushes with `set_canvas`; the engine never calls back to draw. Sized by its buffer where its style leaves an axis unset, though it can shrink below it. Takes no children. See [canvas](rendering.md#canvas).

**Canvas Buffer** — The grid of cells a canvas shows, each a grapheme plus a `CanvasStyle`. Drawn from the canvas's content origin and cropped to its content box. See [canvas](rendering.md#canvas).

**Image** — A node showing decoded pixels, set with `set_image`. Sized by its pixels over the cell size where its style leaves an axis unset; takes no children. See [images](rendering.md#images).

**Image Data** — RGBA pixels at a width and height, shared behind an `Arc` so setting the same image again is free. Decoded from PNG, JPEG, GIF or WebP behind the `decode` feature. See [images](rendering.md#images).

**Image Fit** — How an image fills its content box: `Contain`, `Cover`, or `Fill`. See [images](rendering.md#images).

**Image Protocol** — How the document draws images: `Auto`, `Kitty`, `Sixel`, `ITerm2`, or `HalfBlock`. `Auto` takes the first the terminal is detected to support, in that order, with iTerm2 left out inside a multiplexer. See [images](rendering.md#images).

**Image Cell** — A grid cell a sixel or iTerm2 image covers, holding the image's id and the cell's column and row in it over the background beneath. Lets the diff, clipping and overlays see an image the terminal draws over cells. See [sixel and iTerm2](rendering.md#sixel-and-iterm2).

**Unicode Placeholder** — A cell holding `U+10EEEE` and two marks numbering its row and column, colored with a kitty image id, which kitty draws as that part of the image. Makes an image ordinary cells. See [kitty placeholders](rendering.md#kitty-placeholders).

**Culling** — Render-time drop of a node whose translated rect lies wholly outside its clip. Paint-only: culled nodes stay in the DOM and in layout. See [culling](scrolling.md#culling).

**Scrollbar** — Overlay strips on a scroll container's last viewport column and row, occupying no layout. See [scrollbars](scrolling.md#scrollbars).

**WhenScrolling** — The auto-hiding scrollbar show mode: appears on offset change, holds, then fades. Scheduled rather than polled. See [`WhenScrolling`](scrolling.md#whenscrolling).

**Terminal Info** — What is known about the terminal: name, multiplexer, color depth, image protocols, default colors, pixel size. Reported, and read only by images, which it decides how to draw and how large. See [what the terminal is](rendering.md#what-the-terminal-is).

**Terminal Probe** — The queries `run()` sends once raw mode is on and before any task reads input, ending with DA1, whose reply means the terminal has answered everything it will. See [what the terminal is](rendering.md#what-the-terminal-is).

**Input Latency** — The time from the input task receiving the oldest input a frame shows to that frame finishing its flush. Only input whose handling asked for a frame is shown by one. See [handlers and input latency](rendering.md#handlers-and-input-latency).

**Counting Allocator** — An allocator wrapper the app installs with `#[global_allocator]` to fill in the heap metrics: live and peak bytes for the process, and what each frame's layout and paint allocated. See [heap](rendering.md#heap).

**Render Cursor** — Cursor metadata produced alongside a frame — position, shape, color, clipped visibility, whether the terminal draws it, and whether it is blinking — without mutating cell content. See [the cursor](rendering.md#the-cursor).

## Reactive UI

*Explained in [reactive UI](reactive-ui.md). These belong to `tuidom-ui`, not the engine.*

**Signal** — A `Copy`, `Send + Sync` handle to a value in the reactive runtime. Reading it inside a derived or effect subscribes that computation to it. See [signals](reactive-ui.md#signals).

**Derived** — A memoized computation over signals, recomputed lazily on the next read after something it read changes. Its value type is `PartialEq`: a recompute equal to the old value reruns nothing that reads it. See [derived values and effects](reactive-ui.md#derived-values-and-effects).

**Effect** — A side effect that runs once and again whenever a signal or derived it read changes. Every reactive binding in a view is one. See [derived values and effects](reactive-ui.md#derived-values-and-effects).

**Batch** — A group of writes whose effects flush once, when the outermost `batch` closes. See [batching](reactive-ui.md#batching).

**Scope** — The owner of the signals, effects, cleanups and tasks created while it is entered, all freed when it is disposed. Every mount, component and branch has one. See [scopes own everything](reactive-ui.md#scopes-own-everything).

**Context** — A value provided to a scope's descendants and found by type with `use_context`, the nearest provider winning. See [context](reactive-ui.md#context).

**View** — A description of a subtree, holding no engine state until it is mounted under a node. See [two layers](reactive-ui.md#two-layers).

**`view!`** — The template macro that lowers elements, text, attributes and control flow to view builder calls. A literal value is applied once; any other expression binds reactively. See [templates](reactive-ui.md#templates).

**Component** — A `#[component]` function building a subtree. Its body runs once per mount and updates only through the signals it reads. See [components](reactive-ui.md#components).

**Reactive Body** — A `#[component(reactive)]` body, rewritten before compiling so its signal names read and write as plain values. See [reactive bodies](reactive-ui.md#reactive-bodies).

**Prop** — A component parameter. It arrives in the body as a signal, seeded once from a literal or kept synced from any other expression. See [components](reactive-ui.md#components).

**Children** — A `Copy` thunk of caller content, built where the component body places it. A component taking several is said to have slots. See [children and slots](reactive-ui.md#children-and-slots).

**Callback** — A prop the parent fills with a closure for the child to call, optionally returning a value. `Clone`, not `Copy`. See [callbacks](reactive-ui.md#callbacks).

**Dynamic Block** — What an `if`, `match` or view hole lowers to: content rebuilt in place when a signal read while producing it changes. See [structure that changes](reactive-ui.md#structure-that-changes).

**Keyed List** — What `each` lowers to: items diffed by key, so a surviving key keeps its nodes, and their runtime state, across a reorder. See [structure that changes](reactive-ui.md#structure-that-changes).

**Portal** — Content mounted as the last children of the document root so it draws over everything, while staying in the scope that declared it. See [portals](reactive-ui.md#portals).

**NodeRef** — A handle a template binds to an element with `ref:`, for focusing, scrolling, animating or reading layout from code that never sees the `NodeId`. See [reaching the document](reactive-ui.md#reaching-the-document).

**Virtual List** — A list that mounts only the items in view, through the keyed differ, with spacers holding the rest of the range. See [large collections](reactive-ui.md#large-collections).

**Item Key** — `VirtualList::key`, the identity a virtual list follows its items by instead of their index, so an insertion before the window keeps mounted items, their measured heights and the first item's row. See [large collections](reactive-ui.md#large-collections).

**VirtualListRef** — A handle to a mounted virtual list's window math, for scrolling an item into view. See [large collections](reactive-ui.md#large-collections).

**Virtual Grid** — A grid that mounts only the cells in view: a window of uniform rows and one of columns of known widths, shared by every row. See [large collections](reactive-ui.md#large-collections).

**VirtualGridRef** — A handle to a mounted virtual grid, for scrolling a row or column into view and reading its column window. See [large collections](reactive-ui.md#large-collections).

**App** — The entry point that owns the document, mounts the root view, wires off-task writes to the event task, and runs the engine loop. See [running an app](reactive-ui.md#running-an-app).

**Harness** — A headless test driver that mounts a view through the same wiring as `App` and keeps the screen settled between steps. Behind the `testing` feature. See [testing with Harness](reactive-ui.md#testing-with-harness).

## Components

*Explained in [components](components.md), and the look they add up to in [look and feel](look-and-feel.md). These belong to `tuidom-components`.*

**Native Style** — The look the default theme draws and an app keeps by laying itself out the same way, after opencode's: flat fills on a near-black base, colors chosen by role, one purple accent, three text levels, no box borders. See [look and feel](look-and-feel.md).

**Vim Mode** — A `TextArea` setting, `vim: true`, that makes it edit like vim: normal, insert, visual and visual-line modes with counts, operators, a register and undo, and the current mode in a two-way `vim_mode` signal. See [vim mode](components.md#vim-mode).

**Popover** — A themed floating surface mounted while open, placed against a node or screen cell, with optional focus trapping and dismissal on Escape or an outside press. See [popups and the palette](components.md#popups-and-the-palette).

**Theme** — A palette, a shape, and whether the root is painted. Installed once with `install_theme`, whose returned signal switches it in place. See [installing a theme](components.md#installing-a-theme).

**Palette** — The twenty-six colors a theme declares as color variables, named after shadcn's (`--primary`, `--muted`, `--ring`, `--chart-1`, …) plus a few of its own. Three surface levels, three text levels and one purple `--primary` in both the dark and the light palette. Components reference only these. See [what a theme holds](components.md#what-a-theme-holds).

**Shape** — The non-color half of a theme: border charset, a surface each for buttons, fields and containers, density, focus mark, and row highlight. Flat surfaces and the accent bar by default. See [what a theme holds](components.md#what-a-theme-holds).

**Surface** — How buttons, fields or containers are framed: `Bordered`, `HalfBlock`, or `Flat`, the fill alone and the default. See [what a theme holds](components.md#what-a-theme-holds).

**Density** — How much padding sits inside controls: `Compact` or `Comfortable`. See [what a theme holds](components.md#what-a-theme-holds).

**FocusMark** — How a focused component shows it: `Bar` draws the accent bar on a flat field or button or a tab, `Ring` recolors its edge to `--ring`, `Underline` underlines its label, `Reverse` swaps its colors. Components with no bar take `Bar` as `Ring`. See [what a theme holds](components.md#what-a-theme-holds).

**RowHighlight** — How a collection draws its selected row: `Fill` changes the row's colors, `Bar` draws the accent bar over a lighter fill and keeps the text bright. See [what a theme holds](components.md#what-a-theme-holds).

**Accent Bar** — A thin purple `┃` down the left edge of a focused field, button or tab, or a selected row, drawn as a left-only border beside the fill, on what is behind it, in a column kept blank when unmarked, so nothing moves. An app draws it down a box of its own with `accent_bar()`. See [what a theme holds](components.md#what-a-theme-holds) and [the accent bar](look-and-feel.md#the-accent-bar).

**RootBackground** — Whether the document root is filled with `--background` (`Paint`) or left to the terminal (`Transparent`). See [what a theme holds](components.md#what-a-theme-holds).

**ThemeScope** — A box re-theming its subtree: it declares its own palette, shadowing the outer one, and provides its theme to the components inside. See [switching and scoping](components.md#switching-and-scoping).

**Mark** — A row of a `List` or `Table`, or a node of a `Tree`, picked for a bulk action apart from the selected row, and kept in the `marked` set the app binds: indices for a list or table, ids for a tree. See [data](components.md#data).

**Sort** — Which `Table` column the rows are ordered by, and whether descending, held in the `sort` signal the app binds. The table shows and changes it; the app orders the rows. Only a column built with `Column::sortable()` can be sorted by. See [data](components.md#data).

**ListKeys** — The keys a `List`, `Table` or `Tree` acts on, each action bound to any number of keys, provided as context for a subtree or passed to one collection as `keys`. See [data](components.md#data).

**FileSource** — Where a `FilePicker` reads folders from: the local disk, `LocalFiles`, unless given, or anything an app can list asynchronously. See [data](components.md#data).

**FilePickerRef** — A handle to a mounted `FilePicker`, made with `file_picker_ref()` and passed as `handle`, whose `refresh(folder)` reads one folder again. See [data](components.md#data).

**Tree Mark** — What a `Tree` node draws between its fold marker and its label: spans in their own colors, such as a status dot, or a spinner. Kept out of the node's tone and the selection's text color. See [data](components.md#data).

**Suggestions** — A list of items ranked against a query the app passes, floating under an input the app owns. The input keeps focus; while the list is open, the keys `SuggestionKeys` binds (Up, Down, Enter and Escape unless rebound) are the list's. See [containers](components.md#containers).

**SuggestionKeys** — The keys a `Suggestions` list takes from its input while open: up, down, choose and dismiss, each bound to any number of keys, provided as context or passed as `keys`. See [containers](components.md#containers).

**Markdown Line** — One row of Markdown laid out at a width by `markdown_lines`: its spans, and the links on it with their number in the document. For drawing Markdown through a viewport the app keeps. See [data](components.md#data).

**Fact Line** — A status line, `Build · Big Pickle · 2.3s`: facts in a row with a faint `·` between them, each in a `LabelTone`, muted unless given one. Drawn by `FactLine`; named apart from `StatusBar`, which is a footer with two slots. See [primitives](components.md#primitives).

**Toaster** — The wrapper that shows the toasts components send through `use_toaster`, towered from a corner or edge of the screen, the top-right unless placed. See [feedback](components.md#feedback).

## Routing

*Explained in [routing](routing.md). These belong to `tuidom-router`.*

**Route** — An app's own enum of screens, held in a signal. A `match` over it builds the chain; the router has no route type, path matcher or history of its own. See [the route is your enum](routing.md#the-route-is-your-enum).

**Chain** — The layouts a route shows, outermost first, and the leaf inside the innermost one, each given as a closure building its props. See [chains](routing.md#chains).

**Layout** — A chain entry whose component takes `children`, which the chain fills with the next entry. Stays mounted while navigation keeps it. See [what navigation keeps](routing.md#what-navigation-keeps).

**Leaf** — The last entry of a chain: the screen inside the layouts. See [chains](routing.md#chains).

**Entry Box** — The box the router mounts each chain entry in. It fills the slot, takes the entry's style and focus trap, and hides a retained leaf. See [chains](routing.md#chains).

**Retention** — Keeping a leaf mounted but hidden when navigation leaves it, so returning to it finds its nodes and their runtime state as they were. See [retention](routing.md#retention).

## Charts

*Explained in [charts](charts.md). These belong to `tuidom-charts`.*

**Linear Scale** — A linear mapping from a domain of `f64` values onto an axis. Its domain always has a finite, non-zero span. See [scales and ticks](charts.md#scales-and-ticks).

**Domain** — The values a chart's axis covers: set, or taken from the data by a rule each kind of chart states. See [scales and ticks](charts.md#scales-and-ticks).

**Ticks** — Round values along a scale, 1, 2 or 5 times a power of ten apart, where an axis draws its marks and labels. See [scales and ticks](charts.md#scales-and-ticks).

**Dot Grid** — Dots over a block of cells, several to a cell, that lines and points are plotted on. See [lines and points](charts.md#lines-and-points).

**Marker** — How a dot grid draws its dots: braille, 2 by 4 a cell; half blocks, 1 by 2; or a `•` per cell. See [lines and points](charts.md#lines-and-points).

**Plot Area** — The cells a chart's axes leave for its data, and the only cells its scales map onto. See [axes](charts.md#axes).

**Band** — The cells one bar takes along a bar chart's category axis. Every band is as wide. See [bars and sparklines](charts.md#bars-and-sparklines).

**Sparkline** — A column of blocks per value with no axes, the newest at the right. See [bars and sparklines](charts.md#bars-and-sparklines).

**TickLabels** — A chart component's labels for a numeric axis: compact, or from a closure. See [chart components](charts.md#chart-components).

---

*Additional terms will be added as new concepts are introduced during development.*
