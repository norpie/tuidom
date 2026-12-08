# Scrolling

Scrolling in tuidom is deliberately cheap: a wheel tick never re-runs layout, unless an
anchored node exists. Everything below follows from that one decision.

Terms in **bold** are defined in the [glossary](GLOSSARY.md#layout--positioning).

## Making something scroll

Overflow is per axis:

```rust
use tuidom::style::{Overflow, Style};

let mut pane = Style::new();
pane.overflow_y(Overflow::Scroll);      // clips and scrolls vertically
pane.overflow_x(Overflow::Clip);        // clips horizontally, no scrolling
```

- `Visible` (default) — content spills out and stays visible
- `Scroll` — content is clipped to the box, and the axis scrolls
- `Clip` — clipped with no scrolling and no scrollbar

`overflow(v)` sets both axes at once.

### Overflow does something to *layout*, not just painting

This is the part that is easy to miss. A `Scroll` or `Clip` axis **drops the automatic
content-size floor** for that axis.

Normally a flex container is at least as large as its content — that floor is what stops
boxes collapsing. But a container that cannot be smaller than its content can never
overflow, and a container that never overflows can never scroll. Dropping the floor is what
makes overflow possible in the first place.

The practical consequence: setting `overflow_y(Scroll)` on a container whose height is
`Auto` usually does nothing visible, because the container still sizes to its content.
Scroll containers need a bounded height: a fixed `Length::Cells`, a `Percent` of a definite
parent, or `flex_grow` inside a bounded parent. Flex grow alone is not enough. Every flexible
column item between the container and the nearest definite height must also have
`min_height(0)` or clip its vertical overflow. Otherwise it floors at the container's content
and the container grows to match. See
[minimum and maximum sizes](layout.md#minimum-and-maximum-sizes).

## Scroll offset is runtime state

A **scroll offset** is not style. Like focus, it lives on the document keyed by `NodeId`:

```rust
let offset = doc.scroll_offset(node);    // ScrollOffset { x, y }

doc.scroll_to(node, 0, 40)?;             // absolute, in cells
doc.scroll_by(node, 0, -3)?;             // relative
```

Offsets are clamped to content minus viewport, measured by the same layout pass that
produced the rectangles. When a relayout shrinks the content, stored offsets are **re-clamped**
— so a list that loses half its rows does not stay scrolled into empty space.

### Scrolling to content not laid out yet

Clamping against the last layout has a catch: content added since then has no range yet. A
`scroll_to` right after appending a row, to bring that row into view, would stop short of it.
So `scroll_to` also remembers an offset it had to clamp, and the next frame's layout asks for it
again against the range it measures, firing `on_scroll` if that moves the offset, as a re-clamp
does. The scroll lands in the frame that first shows the new content.

The request lasts one frame. Any other scroll of the node before then cancels it, so a wheel tick
in between wins, and a frame that needs no relayout drops it, since the range it was clamped to
still holds. An offset past even the new end goes as far as the new end.

### Following the end

A log or chat pane wants the opposite case handled too: when content grows while the pane is
scrolled to the bottom, it should stay at the bottom. `scroll_follow_end: true` on a container
whose `overflow_y` is `Scroll` does that. After each relayout, a follower whose vertical offset
was at the end of the range it had at its previous layout is moved to the end of its new range,
and gets an `on_scroll` event for it, like a re-clamp.

The app could scroll to the end after each line it adds, but only after checking whether the
pane was at the end before the line arrived, against a range that is about to change. The layout
pass already knows both ranges, so the rule lives there.

The rule needs no flag of its own. Scrolling up leaves the end, so the next layout leaves the
offset alone; scrolling back to the end makes it follow again. A follower that has never been
laid out counts as at the end, so one mounted with more content than fits starts at the
bottom. While a follower is hidden, its last range is kept, so showing it again does not
mistake a scrolled-up offset for the end.

### Keeping place when content changes above

An offset counts cells from the top, so a row inserted above the view, or a row above it that
grows, pushes everything on screen down. A chat that loads older messages at the top, or a log
whose earlier entries expand, would jump each time. `scroll_anchor: true` on a container whose
`overflow_y` is `Scroll` keeps the place, as CSS `overflow-anchor` does in a browser.

Each relayout first picks the container's anchor from the layout it is about to replace: the
first child that was on screen, at the offset as it stands now, so a scroll since the last frame
counts. After the pass, the offset moves by however far that child moved, which draws it on the
row it was on before. The move is clamped to the new range and reported by `on_scroll`, like a
re-clamp. The app could do this itself, by noting the top child and how far into it the view
was and scrolling after the change, but only layout knows where the child lands.

The rules for the cases that compete with it:

- **At offset zero nothing is held.** A view at the top shows content inserted above it, which
  is what a list whose newest items go first wants.
- **Following the end wins.** A `scroll_follow_end` container at its end goes to the new end; one
  scrolled up from it is anchored.
- **A pending scroll request wins.** A `scroll_to` that asked past the range is applied as it
  asked, since it is the app saying where to go.
- **A container shown again is not anchored** on the pass that shows it: it was not drawn, so
  there is no row to keep.
- **The anchor is a node.** Only children laid out last frame can be picked, so a child added in
  the same change is passed over, and if the anchor is removed, the next child that was on
  screen holds the view instead.

Only direct children in flow are candidates, and only the vertical axis is held. Put the rows
straight under the scroll container; a wrapper box between them would be the only child and
hold nothing.

The consequence of it being runtime state, and the reason it matters more than it looks:
**removing a node and recreating an identical one loses its scroll position.** Anything
built on tuidom must patch live nodes rather than rebuild subtrees. See
[architecture](architecture.md#where-state-lives).

## Layout is scroll-invariant

Scrolling never re-runs taffy. The offset is applied at **paint** time, as a translation of
the container's descendants.

That is why a wheel tick is nearly free, and why scroll offsets can be clamped against a
layout pass that ran before the scroll happened — the geometry has not moved, only the
window onto it.

The exception is an [anchored](layout.md#anchored-positioning) node, which is placed from
where its anchor is drawn, scrolling included. While one exists anywhere in the document, a
scroll marks layout dirty and the next frame runs a full pass, so the node moves in the same
frame as its anchor. Remove the anchored node and scrolling is back to paint only.

## The scrollport

The **scrollport** is the region descendants are bounded to: the node's *padding box*, which
is its rectangle deflated by any border.

Content therefore slides through the padding but never over the border — which is what you
want, since a border is a frame and content scrolling across it would look like a rendering
bug.

Clipping is **per axis**. An axis left `Visible` stays unbounded, so a pane that scrolls
vertically but lets content spill horizontally behaves exactly that way rather than clipping
both.

```rust
if let Some(view) = doc.get_node(node) {
    if let Some(layout) = view.layout {
        layout.scrollport;      // the clip region
        layout.max_scroll_y;    // how far it can scroll
    }
}
```

## Wheel routing and chaining

A wheel event does not go to whatever the mouse is over. Routing walks from the hit node
**rootward** to the nearest container that is scrollable on the wheel's axis *and can still
move in the wheel's direction*.

That last clause is **scroll chaining**. A container already at the end of its range passes
the wheel to the ancestor beyond it, so scrolling to the bottom of an inner list continues
into the page behind it instead of dead-ending.

Inert and disabled containers are skipped, the same way they swallow the wheel event itself.

To take the wheel yourself:

```rust
doc.on_wheel(slider, |event| {
    adjust(event.delta);
    event.prevent_default();     // suppress the default scroll entirely
})?;
```

Horizontal wheel input arrives two ways — `ScrollLeft`/`ScrollRight` from terminals that
send it natively, and shift+vertical from terminals using the older convention. Both are
normalized to `WheelAxis::Horizontal` and routed to `overflow_x` containers.

A shift that picked the axis is consumed by that normalization and does not appear in the
event's `modifiers`, so both spellings report the same thing for the same gesture. Every
other modifier passes through — see [modifiers](events.md#modifiers).

## Keyboard scrolling

PageUp/PageDown and Home/End scroll too, through the same rootward walk and the same
chaining rule as the wheel. What differs is where the walk starts, tried in order:

1. the **focused** node
2. the node under the **pointer**
3. the active focus context

The pointer is a fallback rather than a priority, and the reason is that
[hover is focus](focus-and-selection.md#hover-is-focus): mousing over a focusable node
already focuses it, so the two only disagree over a subtree with nothing focusable in it —
a log pane, a rendered document, a read-only list. Exactly the case that would otherwise
have no way to scroll from the keyboard.

Letting the pointer *outrank* focus would break the opposite case: Tab to a widget, press
PageDown, and a mouse parked elsewhere decides what moves. A keyboard user has no reason
to think about where the pointer is sitting.

```rust
use tuidom::event::{KeyCode, KeyModifiers, ScrollKeys};

let mut keys = ScrollKeys::default();     // page keys, Home/End; no arrows
keys.down.push((KeyCode::Char('j'), KeyModifiers::empty()));
doc.set_scroll_keys(keys);
```

Arrows are unbound on purpose. They are spatial focus navigation, and a document where an
arrow sometimes moves focus and sometimes scrolls has no rule a user can learn.

A page is one scrollport height minus a row, so a page leaves a shared line to read
against rather than replacing the whole view.

Two differences from the wheel are worth knowing. Scrolling is the *last* of a key press's
four default actions, so a focused Input consumes the page keys and Home/End before a
container behind it can see them — see [default actions](events.md#a-key-press-has-four-defaults-in-order).
And where a wheel chains between containers, a key does not chain out of an Input: PageDown
with the cursor already at the end of a multiline Input does nothing, rather than paging the
container behind it.

## Culling

Painting drops any node whose translated rectangle lies entirely outside its clip. Where a
subtree's clip is empty, the walk stops rather than descending.

Culled nodes are **still in the DOM and still laid out** — culling is paint-only. That is
what makes it exact for variably sized items: layout has already positioned everything, so
there is no estimation involved and nothing can be wrong about which nodes were skipped.

`Document::visible_rect` answers the same question for one node from outside paint: the part
of it left inside its clip and the terminal, or `None` when paint would draw none of it (see
[reading computed layout](layout.md#reading-computed-layout)).

Culling is not [virtualization](virtualization.md), which decides what exists in the DOM at
all. Culling makes ten thousand rows cheap to paint; it does not make them cheap to lay out.

## Scrollbars

Bars are **overlays**. They draw on the viewport's last column and row and occupy no
layout, so showing or hiding one never reflows content.

```rust
use tuidom::style::{ScrollbarCharset, ScrollbarShow};

let mut s = Style::new();
s.scrollbar_show(ScrollbarShow::WhenScrolling);
s.scrollbar_charset(ScrollbarCharset::half_block());
s.scrollbar_thumb_color(Color::oklch(0.7, 0.02, 260.0));
s.scrollbar_track_color(Color::oklch(0.3, 0.01, 260.0));
```

They are drawn *after* the container's subtree, so a bar covers the content it scrolls but
stays under anything that paints over the container later — a modal above a scrolling pane
covers its scrollbar, as it should.

Four show modes, all gated on the axis actually being scrollable:

| Mode | Behavior |
|---|---|
| `Always` | whenever the axis can scroll (default) |
| `WhenFocused` | while the container or a descendant holds focus — and since hover is focus, also while hovered |
| `WhenScrolling` | appears on offset change, then hides — see below |
| `Never` | no bar |

`ScrollbarCharset::block()` is the full-block default; `half_block()` gives a thinner look.
The charset is the primitive — supply your own four characters if you want.

### `WhenScrolling`

The auto-hiding mode, and the one with real machinery behind it:

```rust
s.scrollbar_show(ScrollbarShow::WhenScrolling);
s.scrollbar_hide_delay(Duration::from_millis(800));
s.scrollbar_fade_duration(Duration::from_millis(300));
```

The bar appears when the offset actually changes, stays while grabbed, then holds fully
visible for `scrollbar_hide_delay` before fading out over `scrollbar_fade_duration` by
ramping alpha into its colors.

Two properties worth knowing. Visibility is a **pure function of the document clock**
against per-container last-activity instants — which is why headless tests can time-travel
and render any phase of the fade deterministically. And the fade is **scheduled, not
polled**: a waiting bar sets one deadline wake at fade start, only the fade itself ticks
smoothly, and a fully faded bar leaves the document as passive as if it never existed.

### Dragging a bar

A left press on a bar **grabs it** as the mouse-down default action — in place of starting
a selection, and in place of the click.

- pressing the **thumb** drags it from where it is
- pressing the **track** jumps the thumb under the cursor and keeps dragging

Either way the press continues as a drag, and each move re-reads geometry from live layout
through the inverse of the thumb math, so it stays exact at both ends of the range rather
than drifting.

Hit-testing a bar resolves to its **container**, not to a phantom node — `node_at` over a
scrollbar gives you the thing that scrolls.

To keep a press on a bar as an ordinary container press:

```rust
doc.on_mouse_down(pane, |event| event.prevent_default())?;
```

## An Input scrolls itself

An Input keeps its cursor in view by moving its own scroll offset, the same one
`scroll_offset` reads and `scroll_to` sets, and it does so whatever its overflow. A multiline
Input scrolls on both axes, or only vertically when it [wraps](styling.md#wrapping-text); a
single-line one scrolls sideways. Its range comes from its own rows rather than from layout:
the rows past its height, and the widest line plus a cell for the cursor after it, past its
width.

Overflow decides only whether the user can scroll it as well. On an axis set to `Scroll` an
Input takes the wheel, chaining to the container behind it once it reaches its end, and shows a
bar. `Visible` and `Clip` mean the same thing on an Input: it never paints past its box either
way, and scrolls only to follow its cursor and through `scroll_to`.

```rust
let mut notes = Style::new();
notes.overflow_y(Overflow::Scroll);
notes.padding(EdgeInsets::new(0, 1, 0, 0));   // the bar's column, so it covers no text
```

The wheel moves the view away from the cursor, which is not drawn while it is out of view, and
the next edit or cursor motion brings the view back to it. The padded column matters most on a
wrapping Input: its lines wrap at the content width, so the bar lands in the padding rather
than on the last column of text, and the lines do not rewrap as the bar appears.

## Observing scrolls

```rust
doc.on_scroll(pane, |event| {
    // fires on any offset change: wheel, scroll_to, scroll_by, a bar drag, or an Input
    // following its cursor
})?;
```

`on_scroll` is **target-only** — it does not bubble, matching the DOM. Nested scroll
containers are common, and a bubbling scroll event would fire an outer handler every time
an inner container moved.

## Where to go next

- [Virtualization](virtualization.md) — when culling is not enough
- [Layout](layout.md) — sizing, and why a scroll container needs a bounded one
- [Events](events.md#default-actions-run-after-listeners) — what `prevent_default` covers
