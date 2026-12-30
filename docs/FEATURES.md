# Features

## Core DOM Model

- [x] Arena node storage — all mutations go through `Document`
- [x] `Document` wraps `Arc<DocumentInner>` — cheap cloning, no explicit Arc wrapping needed
- [x] Thread-safe interior mutability — all methods take `&self`, `Document` is `Send + Sync`
- [x] Permanent document root node — created by `Document::new()`, always exists, cannot be reparented or removed
- [x] `NodeId` is a lightweight, `Copy` integer handle
- [x] Node kinds:
  - [x] Box (generic container, div equivalent)
  - [x] Text (static text content)
  - [x] Frames (cycles through content on a timer — for spinners, ASCII animations)
    - [x] Current frame is a function of elapsed time — no per-flip mutation
    - [x] Measured on the largest frame, so cycling never reflows surrounding content
    - [x] Self-paced: a lone frames node renders at its interval, not the animation tick
    - [x] Frames in spans, each frame drawn in several styles (`create_frames_spans`,
          `set_frames_spans`); setting the same frames or interval again is a no-op
  - [x] Canvas (cells the app draws itself)
    - [x] The app pushes a `CanvasBuffer` with `set_canvas`; nothing calls back during
          paint, and an equal buffer schedules nothing
    - [x] Cells hold a grapheme, optional fg and bg, bold, italic, underline, strikethrough
          and dim; wide graphemes take two cells
    - [x] Cell colors are expressions evaluated at paint, so they follow color variables
    - [x] Sized by its buffer on axes its style leaves unset, as a preferred size flex can
          shrink below; takes no children
    - [x] Drawn from the content origin, cropped to the content box and clip; colors and
          opacity blend, unset fg takes the node's color, unset bg shows what is behind
  - [x] Image (decoded pixels behind an `Arc`, set with `set_image`)
    - [x] `ImageData` from RGBA, or from PNG, JPEG, GIF and WebP behind the default `decode`
          feature
    - [x] Sized by pixels over the cell size; one style-set axis derives the other from the
          aspect ratio
    - [x] Keeps that size in a parent too small for it: an unset `flex_shrink` is 0 on an image
    - [x] `ImageFit::Contain`, `Cover` and `Fill`
    - [x] `set_image_protocol`: `Auto` picks kitty placeholders, iTerm2 outside a multiplexer,
          sixel, then half-blocks, by what is detected
    - [x] Half-blocks: two pixels a cell, transparent halves show what is behind, cached per
          image and size
    - [x] Kitty Unicode placeholders: images as cells, uploaded fitted and compressed in the
          flush before them, deleted when no longer drawn and on exit, tmux passthrough
    - [x] Sixel and iTerm2 drawn over marker cells: redrawn only when uncovered or changed,
          cropped to what is visible, the screen's last row as half-blocks
    - [x] Sixel: 256-color median cut palette cached per image, transparency, heights in whole
          bands, through tmux's own support
    - [x] iTerm2 inline images: PNG at the image's own resolution, passthrough when forced in
          tmux
- [x] Typed style struct for the style properties
- [x] Attributes stored as `HashMap<String, String>`
- [x] Public attributes API: set/get/remove
- [x] `node(id)` for ID-based lookup — also exposes computed layout info (position, size)
- [x] `screen_rect(id)` — a node's rect as drawn, shifted by its scrolling ancestors' offsets
- [x] `visible_rect(id)` — the part of that rect paint actually draws, after clipping and the terminal edge; `None` when none of it is
- [x] `node_at(x, y)` for hit testing — returns topmost node at coordinates
- [x] `text_offset_at(x, y)` — the Text node and byte offset of the glyph drawn at a cell
- [x] Child ordering: `insert_before(parent, child, before_sibling)`, which also moves a node
  - [x] `NotAChild`, with the tree unchanged, when `before_sibling` is not a child of the
        parent
  - [x] Only a Box takes children; other kinds return `NodeCannotHaveChildren`
- [x] `remove_node(id)` deletes a node and its subtree, attached or not, with the state kept
      for them
- [x] Input (text input with cursor, selection, internal state)
  - [x] Full selection support:
    - [x] mouse drag — an Input is an implicit selection boundary, so a drag inside it
          drives the input's own selection
    - [x] ctrl+a, and shift over every motion — shift is read once against the motion
          rather than bound per key, so it extends anything the cursor can do
    - [x] Extension grows from a stored anchor, so shifting back past the start point
          collapses the range and then grows the other way instead of re-anchoring
  - [x] Cursor motions: grapheme (arrows), word (ctrl+arrows), line (home/end), value
        (ctrl+home/end), row and page (up/down, page keys — multiline only)
    - [x] Vertical motion holds a goal column, so a shorter line in between does not
          walk the cursor leftward
    - [x] A single-line input declines up/down so they reach focus navigation; a
          multiline one keeps them and stays put at its first and last line
    - [x] A single-line input declines Enter; a multiline one inserts a line break
  - [x] `multiline: bool` (default false) — single-line vs textarea
  - [x] Soft wrap on a multiline input with `text_wrap: Wrap`: cursor motion, Home/End on the
        screen row, click, drag and the selection highlight all follow the wrapped rows
  - [x] Scrolls through the document's scroll offset, so `on_scroll`, `scroll_to` and, with
        `overflow: Scroll`, the wheel and a scrollbar work on it like on any container
    - [x] Which side of a soft break the cursor is drawn on is remembered, so End and a click
          past a row's end stay on that row
  - [x] `mask: Option<char>` (default None) — for password fields
  - [x] Focusable by default
  - [x] `on_input` fires on value change — the edit is a key *default action* that runs
        after listeners, so nothing outside could otherwise observe a keystroke

## Cursor

- [x] Cursor metadata — render frames expose cursor position/style separately from grid cells
- [x] Cursor style metadata (document-wide default, per-node override):
  - [x] Shape: block, underline, bar
  - [x] Cursor color follows the focused node's resolved foreground color
- [x] The cursor follows the terminal window's focus:
  - [x] A block is painted as an inverted cell while the window is focused, and left to the
        terminal while it is not, which most terminals draw hollow
  - [x] Bar and underline are always the terminal's own cursor
  - [x] Blinks for 5 seconds when the window regains focus or an input gains it, on the
        engine's clock for every shape: a painted block skips its inversion and the terminal's
        cursor is hidden in the off phases. A key the input handles ends it
- [x] Multiple cursors are **not built in**: downstream syncs several through events

## Focus Management

- [x] Focus is `Option<NodeId>` per focus context — can be `None`
- [x] Tab order follows DOM definition order — walked from the active focus context, so
      an open modal-like context scopes tab order without a filtering pass
- [x] Focusable nodes can be left out of tab order (`set_tab_stop`) and still take focus from
      the pointer, the arrows and code
- [x] Arrow key navigation based on visual/spatial distance:
  - [x] Press arrow → focus nearest focusable node in that direction
  - [x] Distance measured edge-to-edge
  - [x] Tiebreaker: **implemented differently** — ties break on cross-axis center distance
        first, then paint order (topmost painted wins), not on smallest y. Center distance
        is what makes the nearest *aligned* node win rather than an arbitrary one sharing
        an edge.
  - [x] No wrap — if nothing in that direction, do nothing (downstream can override via events)
- [x] Tab when focus is `None` focuses first focusable node (re-enter cycle)
- [x] Imperative control:
  - [x] `doc.focus(node_id)` — succeeds only if node is in active context (not behind a modal)
  - [x] `doc.blur()` — sets focus to `None` within current context
- [x] Focusable property: Box defaults to false, Input defaults to true (`set_focusable`)
- [x] Escape key behavior:
  - [x] First press: blur current node (focus → None)
  - [x] Second press (when already None): propagates to handlers (e.g., close modal)
- [x] Focus stack for modal nesting (see Stacking Contexts)

## Stacking Contexts & z-index

Solves the "dropdown in modal" problem: a dropdown in one subtree shouldn't unexpectedly paint above unrelated UI. Paint order treats each node's subtree as an atomic unit.

- [x] `z_index: i32` controls paint order between sibling subtrees
  - [x] Lower values paint first, higher values paint later
  - [x] DOM order is the stable tiebreaker for equal values
  - [x] Descendant `z_index` values cannot escape their parent subtree
- [x] Stacking contexts: created explicitly (`stacking_context: true`)
  - [x] Isolation marker for modal/focus policy and future positioning behavior
  - [x] Prerequisite for trapping focus — being a stacking context never traps focus on its own
- [x] Focus integration with stacking contexts:
  - [x] Modal-like downstream components trap focus within a chosen stacking context
  - [x] Content outside the active context is inert: non-focusable, skipped by navigation, swallows input
  - [x] Inert is not disabled — inert nodes merge no style, so background content keeps its appearance
  - [x] Keys dispatch from the active context when nothing is focused, so its handlers see Escape
  - [x] `on_press_outside` on the active context reports a press that landed outside it, for
        closing dropdowns; the press and its release are consumed, so closing the context
        does not let the release click what was underneath
  - [x] A press-outside handler can pass the press through to the node under the pointer once
        it has closed the context, so a right press elsewhere can open another context menu
  - [x] `on_hover_outside` on the active context reports an unpressed pointer move that
        landed outside it, so a menu bar can switch menus as the pointer crosses its triggers
  - [x] Nested modal-like contexts restore focus via a focus stack
- [x] Focus stack for modal-like contexts:
  - [x] `push_focus_context()` — auto-focus first focusable in context, remember the interrupted focus
  - [x] `pop_focus_context()` — restore focus to the previous node
  - [x] `focus_first()` — focus the first focusable node in the active context, for content
        added after the push
  - [x] If stored node no longer exists, is unfocusable, or is disabled, focus is left cleared
  - [x] Removing an open context's node closes it, so focus is never trapped in a dead subtree
  - [x] A context whose node is hidden traps nothing until shown, keeping its focus memory

## Scrolling & Virtualization

- [x] Per-axis `overflow` style: `Visible` (default), `Scroll`, `Clip`
  - [x] A `Scroll`/`Clip` axis drops the content-size floor, so the container can be smaller than its content
  - [x] Layout is scroll-invariant: the offset is applied at paint time, a wheel tick never re-runs layout
- [x] Scroll offset as document runtime state:
  - [x] `scroll_offset` / `scroll_to` / `scroll_by`, clamped to content minus viewport from the layout snapshot
  - [x] Relayout re-clamps stored offsets when content shrinks
  - [x] `scroll_into_view` scrolls every container around a node the least that shows it; Tab,
        Shift-Tab and spatial navigation call it on the node they focus
  - [x] Spatial navigation reaches focusable nodes scrolled out of a scroll container
  - [x] Tab passes over a focusable scroll container while a stop is inside it
  - [x] A `scroll_to` clamped short is asked for again by the next frame's layout, so it reaches
        content added since the last one
  - [x] `scroll_follow_end` keeps a container scrolled to the bottom at the bottom as its
        content grows, in the same layout pass
  - [x] `scroll_anchor` keeps what's on screen in place when content changes above the view
  - [x] An Input's offset is the same runtime state: it scrolls to follow its cursor whatever
        its overflow, over a range measured from its own rows
    - [x] `overflow: Scroll` on an Input axis adds the wheel, chaining and a bar
- [x] Wheel routing: nearest scrollable ancestor on the wheel's axis that can still move (scroll chaining)
  - [x] `prevent_default()` on the wheel event suppresses the default scroll
  - [x] Horizontal wheel events (`ScrollLeft`/`ScrollRight`) route to `overflow_x` containers
- [x] Keyboard scrolling, routed by the same chaining walk from the focused node, then
      the node under the pointer, then the active focus context
  - [x] The pointer is a fallback, not a priority — since hover is focus, the two only
        disagree over a subtree with nothing focusable in it
  - [x] `ScrollKeys` bindings, shaped like `FocusKeys`: page keys and home/end by default
  - [x] No arrows bound by default — those are spatial focus navigation
  - [x] A page is one scrollport height less a row, so a shared line survives the jump
  - [x] Runs last of a key press's three default actions, so a focused input consumes
        home/end and the page keys before a container behind it sees them
- [x] Auto-cull at render time for any overflow-scrollable container:
  - [x] Skip painting nodes outside the visible scroll area
  - [x] Nodes still exist in DOM, just not rendered when off-screen
  - [x] Exact for variable-height items — layout still positions everything; culling is paint-only
- [x] Virtualization primitives (`virtualize` module) — not a widget: the engine provides the math, downstream owns every node
  - [x] Spacer pattern: leading/trailing spacers keep the container's content size at the true total, so clamping, scrollbar geometry, and wheel routing need nothing virtual (spacers must set `flex_shrink(0.0)`)
  - [x] Uniform window math, axis-agnostic — vertical, horizontal, and 2D as the same math run per axis
  - [x] Measurement cache for variable extents: estimates, recorded measurements, logarithmic offset queries, invalidation, anchoring compensation
  - [x] `MeasurementCache::remap` / `Virtualizer::remap`, moving measurements with their items
  - [x] `Virtualizer` window diffing helper: add/remove index ranges + spacer sizes per scroll, no-op inside the overscan margin
  - [x] Tree-compatible: downstream supplies flattened visible rows, tuidom virtualizes the flat sequence — no built-in tree semantics
  - [x] `NodeView` exposes the scrollport and per-axis max scroll for downstream window math
- [x] Built-in scrollbars for overflow containers:
  - [x] Overlay bars: no layout cost, drawn over the viewport's last column/row above the content they scroll
  - [x] Configurable characters/styling (track, thumb colors)
  - [x] Full block default (█), half-block style option (▐▌) for thinner look
  - [x] Show behavior: always, when_focused (hover focuses, so also hover), never
  - [x] Show behavior: when_scrolling — appears on offset change, holds for `scrollbar_hide_delay`,
        fades out over `scrollbar_fade_duration` (both style properties); a grabbed bar stays visible
  - [x] Fade frames are scheduled, not polled: one deadline wake at fade start, smooth ticks only
        mid-fade, fully passive once faded
  - [x] Click/drag on the bar: a left press grabs it as the mouse-down default action
        (`prevent_default()` keeps an ordinary press; no selection, no click)
    - [x] Thumb press drags from where it is; track press jumps the thumb under the cursor and
          keeps dragging
    - [x] Drags map through the inverse thumb math against live geometry, exact at both ends

## Reactivity & Change Propagation

- [x] Channel-based notify — renderer wakes on change, not on timer
- [x] Unchanged writes are no-ops: `set_text_content` with identical content triggers no relayout or re-render
- [x] Completely passive while idle — no polling, no fixed tick rate
- [x] Active rendering only during animations — drives frames until animation completes, then returns to passive
- [x] Change observation is `on_post_frame`, which fires after every rendered frame, read
      together with a snapshot
  - [x] **No finer-grained subscription API**: mutations between frames collapse into one
        post-frame event, so it would only add *what* changed, and nothing is built
        against it yet

## Layout

- [x] Use `taffy` for flexbox layout
- [x] Padding, margin, flex direction (row/column and reverse), flex grow/shrink/basis, flex gap, align-self, align-items, justify-content, flex wrap (including wrap-reverse), align-content
- [x] Sizing in `Length`: `Cells(n)`, `Percent(p)`, or `Auto` (size to content)
  - [x] `min_width`, `min_height`, `max_width`, `max_height`, with `Auto` as flexbox's automatic
        minimum and no maximum; the minimum wins over the maximum
- [x] `display: None` — node and its subtree are neither laid out nor painted
  - [x] Hiding the focused node — or any ancestor of it — blurs, so focus is never
        stranded on something invisible
- [x] 1:1 mapping from DOM nodes to taffy layout nodes
- [x] Custom measure functions for text (terminal cell widths)
- [x] Careful integer rounding of layout results to avoid gaps/overlaps
- [x] Positioning modes:
  - [x] `Position::Flow` (default) — normal flexbox layout
  - [x] `Position::Absolute { x, y }` — signed cell offset from the parent's box origin, removed from flow
  - [x] `Position::Anchored(Anchored::new(anchor, x, y))` — placed against where another node is drawn, edge to edge per axis, in the same layout pass
    - [x] Follows the anchor's scrolling in the same frame; a scroll reruns layout only while an anchored node exists
    - [x] Left out of the frame, subtree included, when the anchor has no layout, is clipped out entirely, or anchors form a cycle
- [x] Centering helpers (terminal cells are discrete — can't always center perfectly):
  - [x] `center()` — one axis at a time; returns `Centered::Even(x)` or `Centered::Uneven { low, high }` when margins differ by 1
  - [x] `Centered::any()` — a single coordinate (left/top-biased) when you don't care about off-by-one

## Styling

- [x] Inline styles only — no CSS selectors, no stylesheets, no cascade
- [x] Explicit inheritance via `StyleValue::Inherit` — nothing inherits unless specified
- [x] Every property is read back with a getter, `style.get_width()`, as the `StyleValue` written
- [x] Style resolution walks parent chain for inherited values, caches results
  - [x] `doc.resolved_style(id)` returns it as `tuidom::style::ResolvedStyle`
- [x] `Style::merge` layers one style over another: set or inherited properties replace,
      unset ones fall through, color variables combine by name
- [x] Pseudo-state style overrides (merged on top of base style):
  - [x] `set_focus_style()` — when node is focused (hover = focus)
  - [x] `set_active_style()` — when node is being pressed
  - [x] `set_disabled_style()` — when node is disabled
  - [x] Merge order: base → focus → active → disabled
  - [x] Disabled is subtree-wide — disabled nodes are non-focusable and swallow targeted events

## Borders

- [x] Traditional box-drawing borders (style property):
  - [x] Presets: single, double, rounded, thick, ascii, none
  - [x] Custom charset support (user-defined characters)
  - [x] Per-side control (top, right, bottom, left independently) — width is always one cell, so per-side control is presence
  - [x] Borders occupy real cells: taffy insets a bordered node's content and children
  - [x] `border_color` is its own property, following the node's foreground when unset
- [x] Half-block edges (opt-in, per side) — not a border: they cost no layout and frame nothing
  - [x] Uses `▀▄▌▐` (and `▗▖▝▘` where two edges meet) with fg/bg colors to end a node's fill on a half cell
  - [x] Balances vertical against horizontal padding, since a cell is twice as tall as it is wide
  - [x] Both colors come from the user: the inner half follows the node's `background` when unset, the outer half keeps whatever is painted underneath
  - [x] Modern look without traditional box-drawing characters
  - [x] A border side meeting an edge draws that corner's glyph, as if both were border sides
- [x] `background_clip: PaddingBox` keeps a node's fill and half-block edges out of its border cells

## Colors

- [x] OKLCH as internal representation — all operations work on OKLCH
- [x] Convert to RGB only at render time
- [x] Caching layer for conversions (OKLCH → RGB is math-heavy)
- [x] `Color` is an expression; `ResolvedColor` is the concrete OKLCH value on `ResolvedStyle`
- [x] Color variable system — cascades down the tree
  - [x] Define at document or node level, children inherit
  - [x] Reference in styles: `color: Color::var("--primary")`
  - [x] Redeclaring shadows for the subtree; a declaration resolves against the parent's scope, so cycles cannot be written
  - [x] An undefined name falls back to the property's default rather than half-applying a derivation
  - [x] `resolve_color` evaluates a color at a node from code, for colors a style cannot reach
- [x] `Color::rgb` and `ResolvedColor::rgb` from sRGB components
- [x] `ResolvedColor` reads back its OKLCH components and alpha, and `to_rgb()`
- [x] Derived color operations (work on OKLCH):
  - [x] `lighten(amount)`, `darken(amount)` — absolute steps, since OKLCH lightness is perceptually uniform
  - [x] `with_hue(h)`, `with_chroma(c)`, `with_lightness(l)`
  - [x] `with_alpha(a)`
  - [x] `mix(other, t)` — blends in OKLCH; borrows the chromatic hue when one side is a gray
  - [x] `contrast()` and `contrast_between(a, b)` — the more readable of black and white, or of two colors, by WCAG 2 contrast ratio
- [x] Derive from current node: `current_bg().darken(0.1)`, `current_fg().with_alpha(0.5)`
  - [x] Resolution order: variables, then `background`, then `color`, then every other color property
  - [x] In `background` and in a variable declaration, `current_bg()`/`current_fg()` mean the *parent's* values — self-reference is otherwise circular
  - [x] `current_bg()` on a transparent node sees through to the nearest painted ancestor
- [x] Declared terminal background (`doc.set_terminal_background`) — not every terminal reports its own, so it is assumed
- [x] Default foreground (`doc.set_default_color`) for nodes with an unset `color`, evaluated per node so a
      variable default follows the nearest declaration
  - [x] The bottom of the `current_bg()` chain, and the base a translucent color blends toward over an unpainted cell
  - [x] An assumption for color math, never painted — unpainted cells still emit the terminal default
- [x] Alpha blending at render time:
  - [x] Render back-to-front (painter's algorithm)
  - [x] Semi-transparent colors blend with buffer content below
  - [x] Translucent background fills preserve existing text content
  - [x] Enables modal overlays, frosted effects, etc.
  - [x] Opacity applies to a node's subtree: each node paints with the product of its own and
        its ancestors' opacity, animated values included (per-node blending, not group
        compositing)
- [x] Selection colors (`selection_bg`, `selection_fg`) — inherited like other colors; unset means reverse video

## Text Selection

- [x] Screen-wide text selection (not just Input fields)
- [x] Selection boundaries — containers marked as `selection_boundary: true`
  - [x] Mouse drag selection respects boundaries, doesn't bleed across — the drag is
        confined to its starting point's boundary for the whole gesture
  - [x] Sidebar, main content, input areas can be separate boundaries
  - [x] An Input is an implicit boundary: dragging inside it drives the input's own
        selection (and click positions the input cursor)
- [x] Unselectable subtrees — `selectable: false`, so a control's text clicks instead of selecting
- [x] Selection state tracked at document level:
  - [x] Which boundary container
  - [x] Anchor/focus as `SelectionPoint` (Text node + grapheme-normalized byte offset);
        consumers see the pair in document order with the end extended past the glyph
        under it, so both endpoint cells are included
  - [x] A point on a non-text cell snaps to the nearest character in the boundary
  - [x] Selection survives scrolling (content-addressed) and is pruned on node removal
  - [x] Keyboard extension: shift+arrows by a grapheme or a screen row, shift+page keys by
        a document height, moving the focus end and leaving the anchor put
    - [x] Extend-only — with nothing selected there is no anchor, and seeding one would
          need a document caret, which the model cannot represent
    - [x] Screen-based, so it reaches only text currently painted; it does not scroll to
          reveal more
        and clamped on text content changes
- [x] API:
  - [x] `doc.selected_text() -> Option<String>` — returns selected text in reading order
        (document order; newline between slices that don't share a screen row)
  - [x] `doc.clear_selection()`
  - [x] `doc.selection() -> Option<(SelectionPoint, SelectionPoint)>`
  - [x] Selection changed event (document-level, fires only on actual change)
  - [x] Selection end event (document-level, once per drag released with text selected,
        carrying the selection and the release cell)
  - [x] Selection press event: targets the Text node under a press on a selected glyph and
        bubbles; `prevent_default()` on a left press keeps the selection
  - [x] `doc.selection_contains(x, y)` — whether a cell is painted as selected
  - [x] `doc.set_copy_on_select(bool)` — copy the selection when a drag over document text
        ends, after the selection end listeners; off by default, Inputs not covered
- [x] Rendering: selected characters use `selection_bg`/`selection_fg` colors (inherited via style system)
  - [x] Unset colors mean reverse video: selected cells swap fg/bg
  - [x] Focused inputs highlight their selection the same way; masked inputs highlight mask glyphs
- [x] No built-in clipboard keybinds — user binds Ctrl+C to `clipboard.set(doc.selected_text())`

## Rendering

- [x] Crossterm as primary backend (possibly backend-agnostic later if easy)
- [x] Virtual screen buffer — full cell-by-cell diff each frame
- [x] Terminal text attributes: bold, italic, underline, strikethrough, dim (sticky SGR state,
      emitted as transitions)
- [x] Spans: a Text node's content set as pieces in styles of their own, colors evaluated at
      the node when painted; a restyle of the same text repaints without a relayout
- [x] Control characters in text, a tab included, drawn as one blank cell each and never sent to
      the terminal
- [x] Soft wrap with `text_wrap: Wrap` on Text and multiline Input, measured, painted,
      selected and hit-tested by row
  - [x] Breaks after whitespace, which stays on the upper row, else between graphemes; never
        through a wide glyph
  - [x] No break after a no-break space (U+00A0, U+2007, U+202F)
  - [x] `spans::wrap`, the rows a wrapping node shows at a width, as spans, for an app's own
        viewport
  - [x] Copying across a soft break inserts no newline
- [x] Changed cells flush as runs: a cursor move only where the next cell is elsewhere, colors only when they change
- [x] Terminal resize handling:
  - [x] Auto-relayout on resize
  - [x] Resize event fired for user handlers
- [x] Optional document-wide maximum FPS cap; uncapped by default
- [x] Unicode / wide character support:
  - [x] Use existing crates (`unicode-width`, etc.) for character width calculation
  - [x] Handle wide characters (CJK, emoji) transparently in text rendering
  - [x] Affects text measurement and rendering
  - [x] Affects cursor positioning in Input — the cursor's cell column is the display
        width of the line prefix, and it takes the width of the grapheme it sits on
  - [x] Avoid hardcoding LTR assumptions — prepare for future bidi support
- [x] A frame never shows a DOM change half applied: the render task lays out and paints only
      between two runtime events, never while one's handlers are partway through
  - [x] Per event, so a burst of input still lets frames in between
  - [x] Direct `Document` calls from other tasks each land whole, but a group of them is not
        held together
- [x] Terminal info (`doc.terminal()`, `on_terminal_info`), reported, and read only by images:
  - [x] Environment guess (`TerminalInfo::from_env`): terminal, multiplexer, color depth,
        `NO_COLOR`, SSH
  - [x] Probe in `run()` before input is read: XTVERSION, OSC 10/11, kitty graphics, XTGETTCAP,
        DA1 as the end marker and sixel flag, with a deadline for terminals that ignore DA1
  - [x] Inside tmux: the attached terminal and `allow-passthrough` from `tmux display-message`;
        image protocols by that terminal's name, never by a passthrough query
  - [x] A `$TMUX` inherited from outside the application's pane is ignored
  - [x] Kitty placeholder support, by the kitty reply and the terminal's name
  - [x] Pixel size, re-read on resize
  - [x] Declared in headless with `HeadlessRuntime::set_terminal_info`
  - [ ] Queries outside Unix

## Event System

- [x] Target + bubble propagation (no capture phase)
- [x] A way for document-level shortcuts to skip keys an Input handles:
      `KeyEvent::edits_input()`, decided by the Input's own rules, so chords and keys it
      declines still reach the shortcut
- [x] `stop_propagation()` to halt bubbling
- [x] Sync handlers only — user spawns for async
- [x] Events:
  - [x] Keyboard: key press
    - [x] Modifiers: shift, control, alt — held state on the event, so chords are
          bindable downstream
      - [x] Super/hyper/meta are **not planned**, for the same reason as key release:
            terminals only report them under the kitty keyboard protocol, so a binding
            would look right and match almost nowhere
      - [x] A control chord keeps its plain letter — ctrl+a is `Char('a')` with control
            held, not a control character — so the modifier is what distinguishes it
      - [x] Shift is set on every capital, so it never counts as a chord for text entry
  - [x] Terminal resize
  - [x] Keyboard: key down, key up — **not planned**: key release needs the kitty
        keyboard protocol, so the API would silently never fire on most terminals.
        `Repeat` is dropped alongside `Release` for the same reason.
  - [x] Mouse: click, mouse down, mouse up, wheel (raw input)
  - [x] `on_pointer_move`: unpressed moves over a node, bubbling, for following the pointer
        without focus
  - [x] Drag: `on_drag` takes presses on a node's subtree (nearest listener wins) and reports
        each held move and the release to that node only; the press selects no text and a
        moved press is no click
    - [x] Modifiers on button, click, and wheel events
      - [x] A click reports the modifiers held at *press* time, not release
      - [x] A shift spent selecting the wheel's axis is not reported, so both terminal
            spellings of a horizontal scroll carry the same modifiers
  - [x] Focus: focus, blur
    - [x] Hover = focus: mousing over a focusable node focuses it (no separate hover state)
    - [x] Hover-to-focus applies to unpressed movement only, so a drag never drags focus
          along with it
  - [x] Scroll: `on_scroll` fires on overflow containers when scroll position changes (target only, no bubble — like the DOM's)
  - [x] Size: `on_size_change` reports a node's content box after a layout that resizes it,
        and once on the first layout after a listener is added (target only, no bubble —
        like ResizeObserver); moves alone fire nothing
  - [x] Input: `on_input` fires on an `Input` node when its value changes (target, then
        bubbles — like the DOM's, so a form-shaped container observes every field)
    - [x] Real changes only: a keystroke that edits nothing, and cursor or selection
          movement, stay silent
    - [x] Programmatic `set_input_value` stays silent, so a two-way binding cannot loop
          back through its own listener
    - [x] No `prevent_default` — it reports a change already made; `prevent_default()` on
          the key press suppresses the edit itself
  - [x] Frame: `on_post_frame` — document-level like resize, fires after each rendered frame with its metrics; DOM mutation in the handler schedules another frame, so handlers pace their mutations
  - [x] Animation: `on_transition_end`, `on_animation_end`, `on_animation_iteration` — node-targeted and bubbling like the DOM's; exempt from the disabled/inert swallow, since they report a change the engine already made
  - [x] Window: `on_window_focus`, `on_window_blur` — terminal window gains/loses OS focus
    - [x] Document-level like resize: no target node, no bubbling
    - [x] Never touches DOM focus or the focus stack — alt-tabbing back returns the
          user to the node they left
    - [x] `doc.window_focused()` — stored, assumed true until the terminal reports
          otherwise, and set before the listeners run
    - [x] Terminals without focus reporting simply never send it; no capability check
- [x] Listener registration returns handle for removal
- [x] `prevent_default()` exists only where a document-level default action does: key presses (input edit, focus, keyboard scroll), wheel (default scroll), mouse down (selection start), and selection press (clearing the selection on a left press)

## Transitions & Animations

- [x] Transitions: property changes animate over time
  - [x] `remove_transition(id, property)`: a running one finishes, later changes apply at once
  - [x] Animatable: opacity
  - [x] Animatable: position (absolute offsets), size (width/height), colors (interpolated
        in OKLCH), padding, margin — layout-affecting values drive the layout engine per
        animation frame while in flight, and only then
  - [x] Not animatable: discrete values (border style, text content, booleans) — and
        non-interpolable states (`Auto` sizes, unset colors, `Flow` position, unit
        changes) snap, like CSS `auto`
  - [x] Configurable duration, easing (including CSS-style `CubicBezier`)
  - [x] Pseudo-state changes (focus/active/disabled) trigger transitions like explicit
        style changes — the merged resolved style is what is diffed
  - [x] Interruption continues from the displayed value; a pure reversal is shortened to
        the share of the duration matching the distance covered
  - [x] `on_transition_end` event (node-targeted, bubbles; interrupted transitions and
        removed nodes fire none)
- [x] Keyframe animations: multi-step property animations
  - [x] Define keyframes at percentages (0%, 50%, 100%, etc.) holding typed
        `AnimatableProperty` values — non-animatable properties are unrepresentable
  - [x] Duration, easing (per segment), iteration count (finite or infinite), direction
        (normal, reverse, alternate)
  - [x] Implicit 0%/100% endpoints from the node's underlying value; animations apply
        over transitions (animations win on conflict)
  - [x] `from_to()` shorthand for simple two-state animations
  - [x] Control: pause (frozen values drive no frames), resume, cancel (no end event)
  - [x] Events: `on_animation_end`, `on_animation_iteration` (node-targeted, bubble;
        boundaries crossed within one frame coalesce)
  - [x] An ended animation holds its last frame until its end listeners have run, so their
        changes and the return to the underlying style land in the same frame
- [x] Frames node handles content-based animation (see Core DOM Model)
- [x] Paced animation frames: default ~60fps tick, `set_animation_fps(None)` unpaces
      entirely; frames nodes self-pace at their flip intervals; idle stays passive

## Async Runtime

- [x] Tokio as the async runtime

## Application Lifecycle

- [x] Async `doc.run().await` — blocks task until quit, can be spawned as separate task
- [x] `doc.quit()` — trigger shutdown from handlers
- [x] Terminal state management:
  - [x] Enter alternate screen on start
  - [x] Manage real terminal cursor from render-frame cursor metadata
  - [x] Restore terminal state on exit (raw mode, alternate screen, cursor visibility)
  - [x] Drop guard restores terminal state after successful setup
  - [x] Setup guard restores partially initialized terminal state if startup fails
  - [x] Panic hook restores terminal state even on crash
    - [x] Chains to the previously installed hook; installed once, only for a real terminal
    - [x] Skipped for panics inside downstream callbacks, which are caught and survived
    - [x] One `Terminal` per process, enforced — a second `run()` is refused, not left
          to corrupt the screen
- [x] Input queue policy: unbounded, coalesced rather than backpressured
  - [x] Adjacent pointer-move runs collapse to the latest, and resizes and terminal info
        each collapse across a run of the two
  - [x] Keys, presses, releases, and wheel ticks are never dropped or reordered
  - [x] Coalescing engages only when the event task is already behind — nothing is
        ever delayed to build a batch
- [x] No built-in Ctrl+C or signal handling — user's responsibility
  - [x] Bind it as an ordinary key press: raw mode clears `ISIG`, so Ctrl+C raises no
        SIGINT and never reaches a signal handler. It arrives as `Char('c')` with control
        held, and quitting on it is a listener calling `doc.quit()`.
- [x] `doc.bell()` — trigger terminal bell
  - [x] Emitted by the next flush, never written from the calling thread
  - [x] Schedules a frame, so it rings when nothing on screen changed
  - [x] Coalesced: several bells before one frame ring once
- [x] `doc.copy_to_clipboard(text)` — OSC 52 clipboard write
  - [x] Emitted by the next flush, after any bell and before the frame, and schedules a frame
  - [x] The last call before a flush wins
  - [x] Write only: the clipboard is never read

## DSL / Node Macro

**Out of scope for the engine.** The framework's `view!` is the only template; the reasons are in
[one template syntax](design.md#one-template-syntax). For code on the engine alone:

- [x] The raw builder API is the supported way to construct a tree, and stays a
      first-class surface rather than something a macro is expected to paper over
- [x] Components are just functions returning `NodeId` — the engine needs no component
      concept for that to work
- [x] Downstream owns reactivity, state management, and any macro layer over this API

## Debugging & Developer Tools

- [x] Tracing integration (`tracing` crate) for internal insight:
  - [x] `error!` on caught handler panics and failed default actions
  - [x] `debug` spans on per-frame paths only, never per-node ones: `frame`, `dispatch`,
        `layout`, `render`, `animation_upkeep`, and the signal runtime's `flush`
  - [x] Style resolution is counted rather than spanned: `style_resolves` and
        `style_cache_misses` on `FrameMetrics`, where a miss count staying above zero means
        something invalidates every frame
- [x] `Debug` on `Document` reads only lock-free fields, so formatting it never deadlocks
- [x] Snapshots: `doc.snapshot()` and `doc.snapshot_node(id)`
  - [x] Read under one tree guard, so the nodes and document-level state are mutually consistent
  - [x] Captures DOM structure, declared and resolved styles, text content, computed layout,
        focus, selection, scroll offsets, and inert and disabled state
  - [x] Plain owned data, not serialized — no restore, since handlers cannot be serialized
- [x] Public performance metrics API:
  - [x] FPS / frame time
  - [x] Node count — laid out and painted per frame, beside `node_count()` for the arena
  - [x] Render latency
  - [x] Layout latency
  - [x] Event latency — input to screen per frame, from receiving the input to the flush that
        shows it
  - [x] Handler time — time spent processing events between frames, and how many
  - [x] Heap — live and peak bytes through an opt-in `CountingAllocator`, and what each
        frame's layout and paint allocated
  - [x] Unchanged frames allocate nothing after the first, and a relayout allocates only
        taffy's own working vectors
  - [x] Opt-in detailed paint and diff profiling, logged as `tracing` debug events

## Testing

- [x] Headless mode — run without real terminal (for CI, tests)
  - [x] Still computes layout, fills virtual screen buffer
  - [x] `render()` for the buffer alone; `render_flushed()` drives the real diff and flush
        stages, with `flush_output()` exposing the bytes a terminal would have received
  - [x] `advance_time(delta)` drives animations, transitions, and frames nodes without
        sleeping, so timing-dependent behavior is asserted rather than waited on
  - [x] `resize(w, h)` dispatches the resize event and drops the buffers; the next
        `render()` re-lays out, as with a real terminal
  - [x] Frames record performance metrics and dispatch post-frame through the shared
        runtime path, so both are observable in tests
- [x] Simulated input:
  - [x] `simulate_key(code)`, `simulate_text("hello")`
  - [x] `simulate_click(x, y)`, `simulate_mouse_down/up(x, y, button)`
  - [x] `simulate_mouse_move(x, y)`, `simulate_mouse_drag_move(x, y, button)`,
        `simulate_mouse_drag(start, end)`
  - [x] `simulate_wheel(x, y, delta)` and `simulate_horizontal_wheel(x, y, delta)` —
        positional, so wheel routing and scroll chaining are exercised for real
  - [x] `simulate_window_focus()` / `simulate_window_blur()`
- [x] Screen buffer inspection:
  - [x] `cell(x, y) -> Option<ScreenCell>`
  - [x] `screen_region(x, y, w, h) -> ScreenRegion`
  - [x] `cursor() -> Option<ScreenCursor>` — position, shape, color, clipped visibility
- [ ] Recording/playback:
  - [ ] `start_recording()` / `stop_recording() -> EventLog`
  - [ ] `replay(log)` — replay with timing via simulated input
  - [ ] Events are serializable (for saving/loading recordings)

## Error Handling

- [x] Infallible where possible — most operations return values directly, no Result
- [x] Invalid tree operations return typed `TuidomError` values instead of panicking
- [x] Event handlers wrapped in `catch_unwind` — one bad handler doesn't crash the app
- [x] Handler panics logged

## Reactive UI (`tuidom-ui`)

- [x] Signal runtime with no `Document` dependency
  - [x] `Copy`, `Send + Sync` signal handles; `set` skips equal values, `update` mutates in place
  - [x] Lazy, memoized deriveds; dependencies found by reading and re-collected each run
  - [x] A derived whose recompute equals its old value reruns nothing downstream
  - [x] A signal's or derived's `with` closure runs with the runtime unlocked, so it may read, recompute and write other signals
  - [x] Effects, and `batch` for one flush over a group of writes
  - [x] Effects a write reruns run in the order they were created
  - [x] `untracked` reads that subscribe nothing
  - [x] A runaway effect loop is stopped and logged rather than hanging
  - [x] An effect that writes what it reads runs again after its current run, not inside it
  - [x] Handles to disposed slots are inert, never dangling
  - [x] A stale derived read from two threads is computed once, and both reads get the new value
  - [x] Panics in effects, deriveds, cleanups, `on_mount` callbacks and rebuilt content are caught and logged
- [x] Scopes own signals, effects, cleanups and tasks, and free them on dispose
  - [x] A scope per effect run, disposed before the next, so context, cleanups and state work in reruns and rebuilt blocks
  - [x] Listeners run in the scope their element is mounted in
  - [x] `Scope::nested` for work that has to outlive the element that starts it
  - [x] `on_cleanup`, and `spawn` for tasks aborted with their scope
  - [x] Context by type with `provide_context` / `use_context`, nearer providers shadowing
  - [x] Off-task writes deferred to the event task and flushed on the next frame
  - [x] No resource type: async data is a task and a signal holding "loading" or the result,
        documented as a pattern
- [x] View layer binding signals to engine nodes, one effect per bound property
  - [x] Dynamic blocks rebuild their content in place on a change
  - [x] Keyed lists move surviving items' nodes, keeping their runtime state
  - [x] Frames nodes from plain or span frames (`span_frames`, `dyn_frames`, `dyn_span_frames`),
        with a reactive interval (`dyn_interval`)
  - [x] Portals mount content under the root while keeping the declaring scope
  - [x] Virtual lists, uniform and measured, mounting only the window in view
  - [x] `VirtualListRef::scroll_into_view`
  - [x] Keyed virtual lists: items keep their node, measurement and row through insertions and removals before them (`VirtualList::key`)
  - [x] Virtual grids, windowing uniform rows and columns of known widths
  - [x] `VirtualGridRef`: scrolling a row or column into view, and the column window
- [x] `view!` template macro
  - [x] Literal values applied once, other expressions bound reactively
  - [x] `if`, `match`, keyed and unkeyed `each`, view holes, `frames`, `portal`
  - [x] `text(..)` and `frames(..)` taking spans as well as anything `ToString`, picked by type;
        a frames list and interval bound reactively like any other value
  - [x] `canvas` with a reactive `buffer:`, and `on_size_change` on every element
  - [x] `image` with reactive `source:` and `fit:`
  - [x] `ref:` and `trap_focus:` attributes
- [x] `#[component]` with props arriving as signals
  - [x] Optional props through `#[prop(default)]`, `#[prop(default = expr)]` and `Option<T>`
  - [x] Missing required props are compile errors
  - [x] `children` and named slots
  - [x] Callback props, optionally returning a value
  - [x] Bound `Signal<T>` props for two-way binding
  - [x] `NodeRef` props
  - [x] Props built and mounted by hand (`ComponentProps`), and assigned newer values while mounted
  - [x] Reactive bodies (`#[component(reactive)]`): signal names read and written as values
    - [x] Method calls and field access read through `with`, their arguments evaluated first
    - [x] Templates, text interpolation and the standard expression macros rewritten
    - [x] `derived!` shorthand, and `signal!` to pass a handle
    - [x] Closures along a read chain may read signals, the chain's own included; one inside a write may not
- [x] `NodeRef` for focus, scrolling, animation, cursor and selection, and reactive focus, scroll, cursor, selection and layout reads
- [x] `on_mount` and `use_document`
- [x] `use_selection()`, the document selection as a `Derived`; `on_selection_end` for the
      calling scope; `on_selection_press` on elements
- [x] `App` with `on_quit` and `copy_on_select`, and `mount_on` / `AppSession` for wiring without a terminal
- [x] `Harness` for headless component tests, behind the `testing` feature
  - [x] Settles before and after every action and before every read
  - [x] Finds nodes by on-screen text or by attribute

## Components (`tuidom-components`)

- [x] Themes from color variables, with native dark and light palettes after opencode's
  - [x] Shape: border charset, a surface each for buttons, fields and containers, density,
        focus mark, row highlight
  - [x] The accent bar on focused flat fields, buttons and tabs and on selected collection rows
  - [x] `accent_bar()` for an app's own boxes
  - [x] `install_theme`, switched in place through its signal
  - [x] `ThemeScope` for re-theming a subtree
  - [x] Popups declare the palette themselves, so scoped themes reach them
  - [x] `--chart-1` to `--chart-5`, and `use_palette` for colors evaluated in code
  - [x] A guide to laying an app out in the native style (`docs/look-and-feel.md`)
- [x] `focus_ref` and `autofocus` on focusable components, taking the focus a trap would give
      its first node
- [x] Every component takes a `style` merged over its own
- [x] Primitives: `Button` (five variants), `Label`, `Divider`, `FactLine`
  - [x] `Label` tones for the three text levels, the accent and the statuses
  - [x] `FactLine`: a status line of facts, each in a tone, a faint `·` between them
  - [x] A `Fact` in parts with their own tones, such as a path with a faint `›`
- [x] Inputs: `TextInput`, `TextArea`, `Checkbox`, `Switch`, `RadioGroup`, `SegmentedControl`, `Select`, `Combobox`, `Slider`, `NumberInput`, `DatePicker`
  - [x] `Combobox` options filtered by typing, ranked by where the query matches
  - [x] The ranking public as `fuzzy::rank` and `fuzzy::matches`, for an app's own lists
  - [x] `Suggestions`: a filtered popup list under an input the app owns, which keeps focus
  - [x] `Suggestions` keys rebindable with `SuggestionKeys`, and its highlight bindable as a signal
  - [x] `Suggestions` hints as descriptions: a left-aligned column, searched after the labels
        (`fuzzy::rank_with_hints`)
  - [x] Popup list rows kept to one line, and `Suggestions` cut to the screen or `max_width` with `…`
        and typing while the list takes Up, Down, Enter and Escape
  - [x] Popup lists scroll past a row limit, eight in a select or combobox
  - [x] Labels, descriptions and error text on `TextInput`, `TextArea`, `Select` and `Combobox`
  - [x] `TextArea` wraps its lines unless `wrap: false`
  - [x] `TextArea` scrolls with the wheel and shows a bar in a column kept for it
  - [x] `TextArea` grows with its lines up to `max_rows`
  - [x] `TextArea` `footer` drawn inside its fill under the text
  - [x] `TextArea` `bar: BarShown::Always` keeps the accent bar on unfocused
  - [x] `TextArea` `vim` mode with a two-way `vim_mode` signal, counts, operators, visual modes, undo and the system clipboard
  - [x] `TextInput` and `NumberInput` `on_submit` on Enter; `TextArea` `submit_on_enter`, Alt+Enter
        breaking a line
  - [x] `SegmentedControl` keeps its width in a row too narrow for it
  - [x] `disabled` on `SegmentedControl`, `Tabs`, `Pagination` and `Calendar`, muted as
        `RadioGroup` is
- [x] `Calendar`, a month of days moved through by key, with `min`, `max`, `today` and a chosen
      first day of the week
- [x] `Date`, with conversions to and from `time::Date` and `chrono::NaiveDate` behind the
      `time` and `chrono` features
- [x] Containers: `Panel`, `Split`, `Tabs`, `Accordion`, `Modal`, `Drawer`, `ConfirmDialog`, `CommandPalette`, `KeyHelp`, `Scrollable`
  - [x] A modal never grows past the screen, so content that can shrink scrolls inside it
  - [x] `Modal` and `Drawer` `on_submit`: Enter in a text or number field inside submits the form
  - [x] `Tabs` with the active tab on a lighter fill and the others muted, on no fill of their own
  - [x] `CommandPalette` groups under headings, with right-aligned muted shortcuts and an `esc` hint
- [x] Feedback: `Spinner`, `SnakeSpinner`, `ProgressBar`, `Badge`, `Toaster` and toasts, `Tooltip`
- [x] Navigation: `Menu` with hints, disabled items, separators and headings; `MenuBar`;
      `ContextMenu`; `StatusBar` (no fill of its own; fits a narrow width by cutting its left side with `…` and hiding the lowest-priority hints) and `KeyHint` (bright key, muted action, a `priority`); `Breadcrumbs`; `Pagination`
  - [x] A menu bar moving between menus from the keyboard and pointer
  - [x] `ContextMenu`, opened by a right press at the pointer or Shift-F10 below the focused
        node, and reopened where a later right press lands
  - [x] A right press selects a `List`, `Table` or `Tree` row, so a context menu acts on it
- [x] Data: `List`, `Tree` and `Table`, virtualized
  - [x] `Table` cells update when a signal they read changes
  - [x] `Table` windows its columns as well as its rows
  - [x] Left and Right scroll a `Table` a column at a time
  - [x] Marking rows of a `List`, `Table` or `Tree` for a bulk action: Space, Shift ranges, Ctrl-A, Escape, Ctrl+click and Shift+click
  - [x] Sorting a `Table` by a sortable column: a header click or `s` and Shift-`s`, with an arrow in the header; the app orders the rows
  - [x] Resizing a `Table`'s columns by dragging the lines in its header, into a widths signal the app keeps
  - [x] `Tree` nodes whose children are loaded when first expanded, through `on_expand`
  - [x] A status tone per `Table` row and `Tree` node, kept off the selected row
  - [x] A muted detail after a `Tree` node's label (`TreeNode::detail`)
  - [x] A leading mark per `Tree` node: a status dot in spans, or a live spinner (`TreeMark`)
  - [x] A `Tree` label or detail in several styles (`label_spans`, `detail_spans`)
  - [x] A tone for `Spinner`, and for a `Tree` node's spinner
  - [x] A `Table` column that grows into the room left (`Column::grow`)
  - [x] `Table` cells as spans (`cell_spans`), kept off the selection's colors
  - [x] `on_reach_end` on a `List` or `Table`, called once as the view comes within `end_within` rows of the end
  - [x] A `List`, `Table` or `Tree` scrolls to a selection the app writes, a row appended in the same batch included
  - [x] `ListKeys`: every key of a `List`, `Table` or `Tree` rebindable, by context for a subtree or by a `keys` prop, half-page moves included
- [x] `FilePicker`, a tree of folders read as they open, picking a file or a folder
  - [x] Folders from any `FileSource`, the local disk by default, a slow one awaited with
        `loading…` shown
  - [x] The selected path as a signal the app reads and writes, a muted detail per entry,
        `FilePickerRef::refresh(folder)` keeping what is open, and `keep_root`
  - [x] A selection written under a folder being read, the first time or again, held until the
        listing arrives
  - [x] The open folders as a signal the app reads and writes (`expanded`)
- [x] `CodeView`, virtualized numbered lines drawn from the caller's highlighted spans, scrolled
      sideways under a fixed gutter
- [x] `MarkdownView` behind the default `markdown` feature: headings, wrapped paragraphs with
      inline marks, code blocks, quotes, nested and task lists, rules and tables, drawn from
      `markdown_lines` with only the rows in view mounted
  - [x] Links reported by `on_link` when clicked, or followed with Enter after Tab reaches them
  - [x] Tables wider than the view shrink their columns and wrap their cells, or stack as
        `Header: value` records when they cannot
  - [x] `markdown_lines`, the same document as styled rows at a width, with each row's links, for
        an app's own viewport
- [x] `LogView`, virtualized lines that follow the newest one until scrolled up, with a count of
      lines added since
- [x] Showcase and tracker examples

## Routing (`tuidom-router`)

- [x] Chains of layouts and a leaf, built from the app's own route enum
- [x] `routed` follows a chain closure, keeping the entries two chains share
  - [x] Kept entries take new props through `ComponentProps::assign`; their bodies never rerun
  - [x] Props closures see the entry's context on every navigation, not only on the first mount
  - [x] The changed suffix disposes innermost first and remounts in the last kept slot
- [x] Each entry in a box of its own, with a replaceable style
- [x] Opt-in focus traps per entry, kept in step with the focus stack
- [x] Retained leaves, hidden in their slot and shown again as they were
- [x] No history, path matching or leave guards: these are app code, with patterns in the guide

## Charts (`tuidom-charts`)

- [x] Draw functions on the engine alone; components behind the default `components` feature
- [x] Linear scales, set or spanning the data, with round ticks and compact labels
- [x] Line and scatter charts on braille, half-block or dot markers
  - [x] Gaps where a value is not finite, and lines cut at a set domain's edge
- [x] Bar charts, vertical and horizontal, with negative values
- [x] Sparklines
- [x] Axes with tick marks and labels, a capped gutter, and crowded labels cut or dropped
- [x] `LineChart`, `ScatterChart`, `BarChart` and `Sparkline` components
  - [x] Colored from `--chart-1` to `--chart-5`, or per series or bar
  - [x] Redrawn when their data or size changes; colors follow the theme at paint
  - [x] Title and legend as nodes
- [ ] Area charts, histograms and stacked bars
- [x] Dashboard example

## Future Considerations

- RTL / bidirectional text support (text rendering, layout direction, Input cursor/selection)
