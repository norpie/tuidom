# Focus and selection

Two systems that both answer "what is the user pointing at" — one for keyboard interaction,
one for text. They share a page because they share a constraint: both are scoped by
containers you mark, and both keep working correctly when content scrolls under them.

Terms in **bold** are defined in the [glossary](GLOSSARY.md#focus--selection).

## Focus basics

Focus is `Option<NodeId>` — nothing is focused by default, and nothing needs to be.

```rust
doc.set_focusable(button, true)?;    // Box defaults to false; Input defaults to true

doc.focus(button)?;
doc.blur();                          // focus → None
let current = doc.focused();         // Option<NodeId>
```

`focus()` fails if the node is not in the active focus context — you cannot focus something
behind a modal, and the error says so rather than silently doing nothing.

### Hidden nodes cannot hold focus

A node under `display: none` — its own, or any ancestor's — is not a focus target. `focus()`
fails on it, tab and arrow navigation skip it, and hiding the subtree a focused node lives
in **blurs it**, firing blur listeners like any other focus change.

That last part is the whole point. Focus is runtime state keyed by `NodeId`, so without it,
hiding the screen someone was typing in would strand focus on an invisible node and keep
routing their keystrokes to it. Style changes settle focus for the same reason tree changes
do.

`opacity: 0` is deliberately *not* included, matching CSS: it hides a node visually without
removing it from layout, and treating it as unfocusable would make focus flicker in and out
across an opacity transition.

### Hover is focus

Mousing over a focusable node focuses it. There is no separate hover state, no hover event,
and no hover style: the focus style *is* the hover style.

A terminal has one pointer and one focused thing. Keyboard and mouse users need the same
affordance, and two nearly-identical visual states that can both be active at once buys
nothing but ambiguity about which wins.

### Keyboard navigation

Tab and Shift-Tab move through focusable nodes in **DOM order**. Arrow keys move
**spatially** — to the nearest focusable node in that direction on screen, measured
edge-to-edge rather than by DOM position.

A focusable node can be left out of tab order with `doc.set_tab_stop(node, false)`. It still
takes focus from the pointer, the arrows and code, and Tab from it moves on from where it sits.
Composite controls use this so the whole control is one stop while each item inside is
hoverable: only the item that should receive Tab is a stop.

A focusable scroll container, one with `Overflow::Scroll` on either axis, is passed over by Tab
and Shift-Tab while a stop is inside it. It is focusable so its arrows can scroll it, which
content with nothing focusable needs; a form inside it scrolls each field into view as Tab
reaches it, and the container's own stop would only cost a press. It still takes focus from
the pointer and from code, and Tab from it moves on to the first stop inside.

Spatial navigation also reaches a focusable node scrolled out of a scroll container, at the
place its offset puts it, and scrolling it into view is part of focusing it, so arrowing
through a long form walks off the bottom of its scroll area. Nearness decides as it does
between visible nodes: the next row just out of view beats a visible node farther below the
container. A node cut off by an `Overflow::Clip` box, which no scroll will bring back, is not a
candidate.

Spatial navigation does not wrap. If there is nothing in that direction, nothing happens;
downstream can implement wrapping in a key handler if it wants it.

A node these keys focus is scrolled into view: every scroll container around it, innermost
first, moves the least distance that shows it, so Tab through a form taller than its scroll
area keeps the field in sight. Focus from the pointer does not scroll, since the pointer is
already over what it focuses, and neither does `focus()` from code, which may be restoring
focus somewhere the user scrolled away from on purpose. Code that wants the scroll calls
`doc.scroll_into_view(node)`, which works on any node, focusable or not.

When ties happen — two candidates the same distance away — they break on cross-axis center
distance first, then paint order. Center distance is what makes the nearest *aligned* node
win, rather than an arbitrary one that happens to share an edge.

Escape has two behaviors, in order: the first press blurs the focused node, and a second
press with nothing focused propagates to your handlers. That is what lets Escape mean "back
out of this field" and then "close this dialog" without either meaning being hard-coded.

Tab with nothing focused focuses the first focusable node, so the cycle is re-enterable
after an Escape.

All of these keys are configurable:

```rust
use tuidom::event::{FocusKeys, KeyCode, KeyModifiers};

let mut keys = FocusKeys::default();   // Tab / BackTab, arrows, Esc to blur
keys.up.push((KeyCode::Char('k'), KeyModifiers::empty()));
keys.down.push((KeyCode::Char('j'), KeyModifiers::empty()));
doc.set_focus_keys(keys);
```

## Focus contexts

A **focus context** is a subtree that traps focus. It is what a modal is built from:

```rust
let mut modal_style = Style::new();
modal_style.stacking_context(true);        // required
doc.set_style(modal_layer, &modal_style)?;

doc.push_focus_context(modal_layer)?;      // opens the trap
// ... later
doc.pop_focus_context()?;                  // closes it, restoring focus
```

Pushing a context **auto-focuses the first focusable node inside it** and remembers the
focus it interrupted. A modal that opens with nothing focused would leave the keyboard user
stranded — they would have to Tab in blind — so the engine does it rather than making every
caller remember to.

A context pushed before its content exists has nothing to focus yet. Pushing first is how a
caller makes the context remember the focus from outside, rather than whatever its own content
focused while it was being built. `focus_first()` then applies the same rule once the content is
in, focusing the first focusable node of the active context.

While a context is active it scopes *everything* about focus. `focused()` reports the
focused node within it, tab order and spatial navigation search only inside it, and
everything outside is **inert**.

The document root is a permanent focus context, so with nothing pushed the whole tree is in
scope. There is no special "no modal open" case in the engine.

### Why a stacking context is required

`push_focus_context` only accepts a node marked `stacking_context: true`. This is not
bookkeeping — it is a correctness rule.

Paint order treats every node's subtree as an atomic unit, so a sibling subtree can paint
*over* an unmarked node. Trapping focus inside a subtree that something else covers would
leave the user typing into a thing they cannot see. Requiring the marker makes that
unrepresentable.

Being a stacking context never traps focus on its own. It only makes a node *eligible*.

### The focus stack

Contexts form a stack, innermost last, with the root context at the bottom. **Each level
remembers its own focused node**, so restoring focus when a modal closes is just a pop
rather than bookkeeping you maintain:

```rust
doc.push_focus_context(dialog)?;       // remembers what was focused underneath
doc.push_focus_context(confirm)?;      // nested modal
doc.pop_focus_context()?;              // back in `dialog`, on the node you left
doc.pop_focus_context()?;              // back underneath, on the node you left
```

If a remembered node no longer exists, is no longer focusable, or has since been disabled,
focus is left **cleared** rather than moved somewhere else. Jumping to a node the user never
selected is worse than an unfocused moment they can resolve with Tab.

Removing an open context's node closes the context, so focus can never be trapped inside a
subtree that no longer exists.

### Hidden contexts trap nothing

A context whose node is hidden — its own `display: none`, or an ancestor's — stays on the
stack but **traps nothing** while hidden. The `display` counted is the one the declared,
active and disabled styles set; a focus style's is ignored, since which node is focused
depends on which context is active. The active context is the innermost one that is
not hidden, so hiding a screen with a dialog open in it makes the rest of the document
interactive again instead of leaving everything inert behind something invisible. Focus
moves to what the next context out remembers, and the hidden context keeps its own memory:
showing it again makes it active and puts focus back where it was inside. A context that
remembers nothing focuses its first focusable node when shown, as a push would, and so does
a context pushed while its node was hidden.

This is what lets a subtree be kept mounted but hidden, a retained screen or a closed tab,
without its focus contexts being popped and pushed by hand. `pop_focus_context` still closes
the innermost context on the stack, hidden or not.

Useful when you are building on this:

```rust
doc.active_focus_context();      // NodeId of the innermost open context not hidden
doc.focus_context_depth();       // how many are open, hidden ones included
doc.is_inert(node)?;             // is this node outside the active context
```

### A press outside the context

A press on an inert node reaches nothing, the root included, so no listener could tell that the
user clicked away from a dropdown. The engine reports it on the context instead:

```rust
doc.on_press_outside(dropdown, move |_| close_dropdown())?;
```

It fires on mouse down, for any button, when the press lands outside the active context's
subtree, on an inert node or on empty space. Only the innermost context hears it, and it does not
bubble, so a dropdown open over a modal closes without taking the modal with it.

The press is consumed unless the handler says otherwise. Closing the context makes the node under
the pointer live again before the release arrives, and without this the release would complete a
click there: a press on the dropdown's own trigger would close the list and then reopen it, and a
press on a button behind it would close the list and press the button. So that press starts no
selection drag or scrollbar grab, and its release delivers no mouse up or click.

Sometimes the press should go on. A right press elsewhere while a context menu is open is meant to
open a menu there, so the press has to reach whatever is under the pointer. The handler asks for
that with `pass_through`:

```rust
doc.on_press_outside(menu, move |event| {
    close_menu();
    if event.button == MouseButton::Right {
        event.pass_through();
    }
})?;
```

The engine checks the pressed node again once the handlers return. If closing the context left it
live, the press carries on as an ordinary one: mouse down, a selection press, and on release a
click. If the context is still open, the press is consumed anyway, since the node is still inert.
Mouse-down observers have already seen the press and do not see it twice.

### A hover outside the context

Hovering focuses the focusable node under the pointer, but an inert node takes no focus, so
nothing can tell the pointer has crossed one. A menu bar needs to: while one menu is open, moving
over another trigger should open that menu instead. The engine reports those moves on the context
too:

```rust
doc.on_hover_outside(menu, move |event| switch_to_trigger_at(event.x, event.y))?;
```

It fires on every unpressed pointer move that lands outside the active context's subtree, not
only on the move that leaves it, and only the innermost context hears it. A move with a button
held is a drag and does not count. `doc.node_at(event.x, event.y)` says what the pointer is over.

Letting a context cover other subtrees as well, such as the bar's triggers, was rejected: it would
change what inert means everywhere, to serve one kind of component.

## Inert versus disabled

Both block interaction. They are not the same thing, and the difference is deliberate:

| | Inert | Disabled |
|---|---|---|
| Cause | outside the active focus context | `set_disabled`, on the node or an ancestor |
| Focusable | no | no |
| Skipped by tab and spatial nav | yes | yes |
| Swallows targeted events | yes | yes |
| **Merges a style** | **no** | **yes** |

That last row is the whole point. Content behind a modal is inert but keeps its normal
appearance — dimming it is a decision for the modal's own scrim, not something the engine
imposes. A disabled control, on the other hand, *should* look disabled, so it merges its
disabled style.

Focus and blur events are exempt from the swallow in both cases, since they report a focus
change the engine has already made. See [events](events.md#blocked-nodes-swallow-events).

## Text selection

Selection is screen-wide, not per-widget: dragging across a Text node selects its content,
the same way a terminal or a browser does.

```rust
doc.selected_text();     // Option<String>, in reading order
doc.selection();         // Option<(SelectionPoint, SelectionPoint)>
doc.clear_selection();
```

### Copying to the clipboard

`doc.copy_to_clipboard(text)` puts text on the system clipboard. It is an OSC 52 sequence
sent with the next flush, like [the bell](events.md#the-bell), so it needs no clipboard crate
and works over SSH, as far as the terminal allows: most accept OSC 52, some only once
configured to, and some cap how much they take. Several calls before a flush send only the
last. Inside tmux it reaches the outer terminal when tmux has `set-clipboard on`.

The text is copied as given, control characters included, though
[text on screen shows them as blanks](rendering.md#placing-text). A selection over a tab copies
the tab. The sequence carries the text base64-encoded, so nothing in it acts on the terminal on the
way, but an app that copies text from elsewhere passes on whatever it holds to where it is pasted.

The engine only writes the clipboard. It never reads it back: a terminal that answers an
OSC 52 query at all may ask the user first, and many never answer.

`doc.set_copy_on_select(true)` copies the selection whenever a drag over document text is
released with text selected, the way many terminals do. It is off by default. The copy runs
after the [`on_selection_end`](#acting-on-a-finished-selection) listeners, as a default action
would, so one that clears the selection copies nothing. A drag inside an Input selects in the
input's own value and is not copied, and neither is a selection extended from the keyboard.

There are **no built-in clipboard keybinds**. Bind one yourself:

```rust
let d = doc.clone();
doc.on_key_press(doc.root(), move |key| {
    if key.code == KeyCode::Char('c') {
        if let Some(text) = d.selected_text() {
            d.copy_to_clipboard(text);
        }
    }
})?;
```

The engine has no business deciding that Ctrl+C means copy rather than interrupt, so which
key copies stays the app's.

### Selection boundaries

A **selection boundary** confines a drag:

```rust
let mut sidebar = Style::new();
sidebar.selection_boundary(true);
```

The rule is that a drag belongs to the boundary of its **starting point** — the nearest
marked ancestor-or-self, or the root if nothing is marked — for the whole gesture. Dragging
out of it does not escape: the focus point snaps to the nearest text still inside the
original boundary.

This is what stops a drag beginning in a sidebar from swallowing the main content when the
cursor wanders. Within one boundary the selected range follows document order, so two
unmarked columns select browser-style — the tail of one plus the head of the other.

An Input is an **implicit boundary**. Dragging inside one drives that input's own selection
rather than the document's, and a click positions its cursor.

### Text that cannot be selected

Controls draw text that is a label, not content: a button's caption, a tab's name. Mark them
**not selectable** and the subtree drops out of selection:

```rust
let mut tab = Style::new();
tab.selectable(false);
```

A press there starts no selection, so a pointer that wobbles a cell before the release still
clicks. A selection dragged from elsewhere across it leaves its text out of the copied range.
Like a boundary, it covers the whole subtree without inheriting: the engine checks the
ancestors when selecting. An Input inside one stays editable.

### Editing an Input from the keyboard

A focused Input claims its own keys before anything else does, and every movement it
understands is one **motion**:

| Keys | Motion |
|---|---|
| Left / Right | one grapheme |
| Ctrl+Left / Ctrl+Right | one word, skipping whitespace runs |
| Home / End | the current line, or the screen row of a wrapped one |
| Ctrl+Home / Ctrl+End | the whole value |
| Up / Down | one screen row, wrapped or not — multiline only |
| PageUp / PageDown | one visible height, less a row — multiline only |

**Shift extends instead of moving.** It is read once against the motion rather than bound
per key, so shift works over every row of that table, and Ctrl+A selects the whole value.

The selection grows from a fixed **anchor**, which is where the cursor was when the run of
extension began. Shifting back past the anchor collapses the highlight and then grows the
other way, rather than starting over — the anchor outlives the collapsed range in between.
After a mouse drag, the anchor is the drag's own starting point.

Two edges are worth knowing. Vertical motion holds a **goal column**, so moving down
through a shorter line and onward returns to the column you started in instead of walking
leftward. And a *single-line* Input has no row to move to, so it declines Up and Down and
they reach focus navigation — which is what makes arrow keys move between the fields of a
form. A multiline Input keeps them: Up on its first line stays put rather than jumping out.
Enter follows the same rule: a multiline Input inserts a line break, and a single-line one
declines it, so a form can bind Enter to submit.

A [wrapping](styling.md#wrapping-text) multiline Input moves over its screen rows, not its
lines, and keeps the goal column across them. Where a row wraps, the offset ending it is also
where the next row starts, so the Input remembers which side the cursor is drawn on: End, a
click past the row's last glyph, or a goal column past it leave the cursor at the end of that
row, and typing inserts there. Any edit or other motion puts it back at the start of the next.
A cursor that would sit past the edge, after whitespace a row overhangs with, is drawn on the
last column, and the Input scrolls only vertically.

### Extending a selection from the keyboard

Shift plus an arrow or a page key moves the selection's **focus** end, leaving its anchor
where the drag put it:

| Keys | Extends by |
|---|---|
| Shift+Left / Shift+Right | one grapheme, crossing into the neighbouring Text node at a node's edge |
| Shift+Up / Shift+Down | one screen row, re-snapped through the same mapping a drag uses |
| Shift+PageUp / Shift+PageDown | one document height, less a row |

Two limits are deliberate, and both are worth knowing before you build on this.

**It extends only.** With nothing selected, shift+arrow does nothing — there is no anchor
to grow from, and the engine has no document caret to seed one. A collapsed selection is
not representable here: `selection()` runs every pair through the end-extension that makes
a drag's last cell inclusive, so an anchor equal to its focus means *one character
selected*, not a caret. A keyboard-only path to a document selection would be a change to
the model, not another binding.

**It reaches only what is painted.** Vertical extension moves a screen row and re-snaps,
so a row past the last visible one lands on the nearest painted line instead of scrolling
to reveal more. Selecting beyond the viewport means scrolling there first.

Inside an Input this does not apply: an Input is an implicit boundary and claims shift+arrow
for [its own selection](#editing-an-input-from-the-keyboard) before the document sees it.

### `SelectionPoint` is content-addressed

A **SelectionPoint** is a Text node plus a byte offset on a grapheme boundary — not a screen
coordinate.

That is what makes selection survive scrolling. The point identifies a position in *content*,
so scrolling cannot move or invalidate it; rendering re-maps it through the current layout
every frame. Points are pruned when nodes are removed and clamped when text content changes.

What you get back from `selection()` is normalized: the anchor/focus pair in document order,
with the end extended past the glyph under it. That extension is why both endpoint cells of a
drag are included — the way terminals select, rather than leaving the last character out.

### Selection colors

```rust
s.selection_bg(Color::oklch(0.5, 0.1, 260.0));
s.selection_fg(Color::white());
```

Both inherit like other colors. **Unset means reverse video** — each selected cell swaps its
own foreground and background. That is the default because it is visible on any theme with
zero configuration, including themes the author never saw.

A drag starting on a non-text cell snaps to the nearest character within the boundary rather
than selecting nothing. A left press clears the existing selection and arms a new drag; if
you want a press that keeps the selection, `prevent_default()` on the mouse down:

```rust
doc.on_mouse_down(node, |event| {
    event.prevent_default();     // no selection cleared, no drag armed
})?;
```

Selection changes are observable, and fire only on actual change:

```rust
doc.on_selection_change(|event| {
    // event.selection: Option<(SelectionPoint, SelectionPoint)>
});
```

### Acting on a finished selection

`on_selection_change` fires on every drag move, which is too often to copy or open anything
from. `on_selection_end` fires once, when a drag over document text is released with text
selected, so a menu or toolbar at the release is one listener:

```rust
doc.on_selection_end(move |event| {
    // event.selection, and the release cell in event.x and event.y
    open_menu_at(event.x, event.y);
});
```

Copying on release needs no listener: that is
[`set_copy_on_select`](#copying-to-the-clipboard).

It fires after the release's mouse up, so a mouse up listener that clears the selection ends
nothing. A press that only clears the selection fires nothing, and neither does a drag inside
an Input, which selects in the input's own value. Extending from the keyboard fires nothing
either: each shift+arrow is already a finished change, which `on_selection_change` reports.

### Pressing on the selection

`on_selection_press` fires when a press lands on selected text, so a right-click menu over
the selection is one listener on the root:

```rust
doc.on_selection_press(doc.root(), move |event| {
    if event.button == MouseButton::Right {
        open_menu_at(event.x, event.y);
    }
})?;
```

It targets the Text node under the pointer and bubbles, so a component can listen on its own
subtree instead. "On the selection" means a cell painted as selected: a selected glyph in the
topmost node drawn there. A cell past the end of a selected line is not on it, and neither is
selected text another node covers. `doc.selection_contains(x, y)` answers the same question
for any cell.

A left press on the selection still clears it and starts a new drag, after the listeners run.
`prevent_default()` on the selection press keeps the selection instead, for a left click that
opens something. The press reaches no selection press listener when something claimed it first:
a prevented mouse down, a scrollbar, a drag listener, or a focus context it landed outside of.

## Where to go next

- [Events](events.md) — dispatch, default actions, and what `prevent_default` covers
- [Styling](styling.md#pseudo-states) — focus, active, and disabled styles
