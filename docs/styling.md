# Styling

tuidom has inline styles and nothing else — no selectors, no stylesheets, no cascade. A
node has a `Style`, and that is the whole model. What replaces the cascade is explicit
inheritance and pseudo-state merging, both covered below.

Terms in **bold** are defined in the [glossary](GLOSSARY.md#styling).
Colors get [their own guide](colors.md); this one covers everything else.

## Style is a struct, not a builder

```rust
use tuidom::style::{Color, EdgeInsets, Length, Style};

let mut panel = Style::new();
panel.width(Length::Percent(100.0));
panel.padding(EdgeInsets::symmetric(2, 1));
panel.background(Color::oklch(0.25, 0.03, 260.0));

doc.set_style(node, &panel)?;
```

Setters take `&mut self` and return nothing, so calls do not chain. This is deliberate:
a `Style` is a value you build once and reuse across many nodes, not a fluent expression
you construct per call site.

```rust
let mut section = base.clone();          // clone and specialize
section.color(Color::oklch(0.82, 0.12, 80.0));
```

For a single change to an already-applied style, `update_style` edits in place:

```rust
doc.update_style(node, |s| s.background(Color::oklch(0.4, 0.1, 30.0)))?;
```

The difference matters for animation, not just ergonomics: both go through the same
change detection, and a property whose *resolved* value moved is what triggers a
transition.

## The `style!` macro

`style!` builds the same `Style` the setters do — it expands to `Style::new()` and a setter
call per entry, and nothing about the value it produces is special:

```rust
use tuidom::style;

let panel = style! {
    width: 100%,
    padding: 1 2,
    flex_direction: column,
    background: --surface.darken(0.05),
    color: inherit,
};

doc.set_style(node, &panel)?;
```

Values are sugared according to the property's own type, and **any Rust expression is
accepted wherever the sugar does not fit** — `gap: FlexGap::new(1, 0)` is as valid as
`gap: 1 0`.

| Property type | Sugar |
|---|---|
| `Length` | `auto`, `12` (cells), `50%` |
| `EdgeInsets` | `1`, `1 2`, `1 2 3`, `1 2 3 4` — CSS edge order |
| `FlexGap` | `1`, or `1 0` for row and column |
| `Color` | `--name`, `white`, `oklch(l, c, h)`, `current_bg`, and `.darken(..)`-style chains over any of them |
| `Sides` | `all`, `none`, or a subset: `top left` |
| `Border` | `none`, `rounded`, or `double top bottom` |
| `Position` | `flow`, `absolute(15, -1)` |
| `Duration` | `300ms`, `2s` |
| enums | the variant in snake_case: `flex_start`, `space_between` |
| numbers | a bare literal takes the property's own type, so `opacity: 1` is not a type error |

Enum variants are not a list the macro carries — it resolves `flex_start` through the
property's own type, so a variant the engine gains works immediately, and one that does not
exist is a compiler error pointing at what you wrote.

Two entry forms are not properties:

```rust
let derived = style! {
    ..base,                             // start from a copy of another style
    --accent: oklch(0.8, 0.15, 60),     // declare a color variable
};
```

`..base` **copies**, so the base stays usable — it is the `base.clone()` above, spelled
shorter. It has to come first, since later entries override it.

One rule is worth knowing before it surprises you: **a bare lowercase ident is always a
keyword or a variant, never a local variable.** `flex_direction: column` means
`FlexDirection::Column` even if a `column` variable is in scope. Parenthesize to mean the
variable:

```rust
let column = pick_direction();
let s = style! { flex_direction: (column) };
```

A parenthesized value is never sugared, which makes it the general escape hatch.

`style!` comes from `tuidom-macros`, which the engine re-exports. It is deliberately usable
without any framework layer on top, and it never gains anything that needs one.

## Three states per property: `StyleValue`

Every property on `Style` is a **StyleValue**, which is one of three things:

| Value | Meaning |
|---|---|
| `Unset` | use the default (the default is *not* the parent's value) |
| `Set(v)` | use `v` |
| `Inherit` | take the parent's resolved value |

This is the whole inheritance model, and it is the one place tuidom deliberately diverges
from CSS. On the web, `color` inherits and `border` does not, and which is which is a
property of the property. Here **nothing inherits unless you ask**:

```rust
let mut child = Style::new();
child.inherit_color();          // explicitly take the parent's color
```

Each property has three setters — `color(v)`, `inherit_color()`, `unset_color()` — so all
three states are reachable for everything. The cost is verbosity when you want a colour
scheme to flow down a subtree; the payoff is that reading a node's style tells you where
every value comes from without knowing a table of which properties are inherited.

For values that *should* flow down a whole subtree, [color variables](colors.md) are
usually the better tool than `Inherit` on every node.

Each property is read back with a getter named after its setter, which returns the
`StyleValue` as it was written. That works on a node's declared style too:

```rust
let style = doc.style(id)?;
if let StyleValue::Set(width) = style.get_width() {
    // the node asks for this width itself
}
```

A variable declared on a style is read with `get_color_var(name)`.

## Layering one style over another

`merge` puts one `Style` on top of another before either reaches a node. Whatever the top
style sets or inherits replaces the value underneath, and whatever it leaves unset keeps it.
Color variables combine by name, with the top style's winning.

```rust
let mut style = button_style();     // the component's own look
style.merge(&user_style);           // the caller's overrides, on top
doc.set_style(button, &style)?;
```

This is how a component accepts restyling without listing every property as a prop. Since
`Unset` means the top style has no opinion, it cannot take a property away from the style
underneath. To get a default back, set the default value explicitly.

Merging works on `Style` values. The [pseudo-state](#pseudo-states) merge is a separate
thing: it happens during resolution, on the node's resolved style.

## `ResolvedStyle`: what the engine actually uses

**ResolvedStyle** is a `Style` with every `StyleValue` collapsed to a concrete value:
inheritance walked, defaults applied. It is what layout and paint read, and it is cached
per node and invalidated when an ancestor changes.

```rust
let resolved = doc.resolved_style(node)?;
assert_eq!(resolved.width, Length::Percent(100.0));
```

Two things about it are worth knowing:

Colors in a `ResolvedStyle` are still **OKLCH**, not RGB. Conversion happens at render
time, per frame, through a cache. Resolution answers *which* color; rendering answers what
bytes that is.

Some fields stay `Option` after resolution, and the `None` carries meaning rather than
representing failure. `border_color: None` means *follow this node's foreground*.
`background: None` means transparent — whatever is behind shows through. Collapsing those
to a concrete default would lose the distinction between "no background" and "a background
that happens to match".

## Pseudo-states

A **PseudoState** merges an additional style on top of the base one. There are three, and
they merge in a fixed order:

```
base → focus → active → disabled
```

Later wins, so a disabled style always beats a focus style on a conflicting property.

```rust
let mut focused = Style::new();
focused.background(Color::oklch(0.45, 0.12, 260.0));
doc.set_focus_style(button, &focused)?;

let mut pressed = Style::new();
pressed.background(Color::oklch(0.35, 0.14, 260.0));
doc.set_active_style(button, &pressed)?;
```

Only the properties you set are merged; everything else falls through to the base style.
So a focus style is a diff, not a replacement.

### Hover is focus

There is no hover state. Mousing over a focusable node **focuses** it, so the focus style
is the hover style. One state, one style, one set of transitions.

This is not a shortcut around implementing hover — it is what a terminal can actually
support coherently. A terminal has one pointer and one focused thing, keyboard and mouse
users need the same affordance, and maintaining two nearly-identical visual states that
can both be active at once buys nothing.

### Active

**Active** is the node currently being pressed. The engine sets it on mouse down — on the
hit node's focus target — and clears it on mouse up *anywhere*.

That "anywhere" is the point: press a button, drag off it, release. Without a
global clear, the button stays visually pressed forever. Clearing on any release means a
gesture that ends outside the node still ends the press.

For activation the engine cannot observe — a keyboard Enter on a focusable box, say —
drive it yourself:

```rust
doc.set_active(button, true)?;      // and `false` to release
```

Setting it on a node that blocks interaction, disabled or inert, is a silent no-op rather than
an error — such a node cannot be pressed, and making callers check first would be noise.
Releasing releases only the node it names: while another node is pressed, it does nothing.

### Disabled

**Disabled** blocks interaction across a whole subtree. A node is *effectively disabled*
when it or any ancestor is disabled, and effectively disabled nodes:

- cannot be focused
- are skipped by tab and spatial navigation
- **swallow** targeted events rather than bubbling them to enabled ancestors

That last one is the one to be deliberate about. A disabled button inside an enabled panel
does not deliver its clicks to the panel — the event stops. Otherwise disabling a control
would silently reroute its interactions to whatever contains it, which is worse than doing
nothing.

Every effectively disabled node merges its own disabled style, so the whole subtree greys
out from one flag rather than needing a style per descendant.

Note that disabled is *not* the same as inert, which blocks interaction outside an active
focus context. Inert nodes merge no style at all — content behind a modal keeps its
appearance. See [inert versus disabled](focus-and-selection.md#inert-versus-disabled).

## Borders

A **Border** is one **BorderCharset** plus the **Sides** it is drawn on:

```rust
use tuidom::style::{Border, BorderCharset, Sides};

let mut s = Style::new();
s.border(Border::new(BorderCharset::rounded()));                    // all four sides
s.border(Border::new(BorderCharset::single()).with_sides(Sides::new(true, false, false, false)));
```

`BorderCharset` has named constructors — `single`, `double`, `rounded`, `thick`, `ascii` —
but the charset itself is the primitive: eight characters, four edges and four corners.
You can supply your own. There is exactly **one charset per node**, and that is a real
constraint rather than an oversight: a corner character is drawn from the charset, and a
double-top-meets-single-left corner has no character that exists.

**Borders occupy real cells.** Layout insets a bordered node's content and children by one
cell per drawn side, so a border frames content instead of painting over it. Adding a
border to a node makes its content area smaller — which is what you want, and worth
knowing before you wonder why text reflowed.

Border color is a separate property, and follows the node's foreground when unset:

```rust
s.border_color(Color::oklch(0.7, 0.15, 30.0));
```

### Sides are presence, not width

**Sides** is four booleans. Every edge treatment in tuidom is either on a side or it is
not — there is no width, because a terminal cell is the unit and half a cell is not
available.

Corners follow from that: a corner cell gets its corner character only when *both* adjacent
sides are drawn. With only one of them present, that side runs straight through the corner,
so a top-only border comes out as a clean horizontal rule rather than a rule with two
stray corner glyphs on the ends.

## Half-block edges

A **half-block edge** ends a node's fill halfway into its own outermost row or column,
using a half block (`▀▄▌▐`) — or a quadrant block (`▗▖▝▘`) where two edges meet:

```rust
s.half_block_edges(Sides::new(true, false, true, false));   // top and bottom
s.half_block_inner_color(Color::oklch(0.3, 0.05, 260.0));
```

**This is not a border.** It frames nothing, and it costs no layout — it repaints cells the
node already owns, so turning it on never reflows anything. Its entire purpose is the
boundary between two colors.

The reason it exists is the terminal's cell aspect ratio. A cell is about twice as tall as
it is wide, so one row of vertical padding reads as roughly two columns of horizontal
padding, and a box padded `1` on every side looks squashed. Ending the fill on a half cell
is what balances the two.

Both colors are yours. The inner half follows the node's `background` when unset; the outer
half, when unset, keeps whatever is painted underneath — which is what makes the edge blend
into arbitrary content rather than requiring you to know what is behind it.

Side half blocks and quadrant corners render unevenly in some terminals, so top and bottom edges
are the safe choice. The [components](components.md#what-a-theme-holds) draw only those on their
half-block buttons and containers.

A border side that meets a half-block edge counts the edge as a drawn side at that corner: a
left-only border with a half-block bottom edge ends in the charset's `bottom_left`, and runs
straight above it. The edge itself is still no border, and draws nothing in the border's cells.

## Background clip

A node's fill reaches its outer edge by default, so it runs under the border. With
`background_clip: PaddingBox` the fill, and any half-block edges, cover the padding box only,
and the border's cells keep whatever is painted under the node:

```rust
s.background_clip(BackgroundClip::PaddingBox);
s.border(Border::new(BorderCharset::single()).with_sides(Sides::new(false, false, false, true)));
```

That puts a one-column bar on the surface behind a filled node, as the components' accent bar
does. The property is not inherited, and `style!` takes `background_clip: padding_box`.

## Text attributes

`bold`, `italic`, `underline`, `strikethrough` and `dim` are independent boolean properties
on `Style`. They are separate here because they merge separately — a focus style can add bold
without disturbing italic.

```rust
let mut heading = Style::new();
heading.bold(true);
```

They are emitted as sticky SGR state and only written when they change between cells, so
a long run of bold text costs one escape sequence rather than one per character.

Bold and dim share one escape to end them, so ending either ends both and the engine sets the
other again. Text that is both is drawn by most terminals as one or the other, or neither: they
are opposite intensities, not separate effects. `dim` suits text that should recede without a
color of its own; a muted color from the palette does the same while staying readable on any
background, which is why the components use that instead.

## Text in several styles

A Text node's style applies to all of its text. Highlighted code or a paragraph with a bold word
needs more than one, and setting the node's text as spans gives that:

```rust
use tuidom::spans::{Span, SpanStyle};

doc.set_text_spans(node, [
    Span::new("fn", SpanStyle::default().color(Color::var("--primary")).bold()),
    Span::plain(" main() {}"),
])?;
```

The spans' text joined is the node's content, so a span is only how part of it is drawn:
layout, wrapping, selection and copying see one string, as for plain text, and a word in a span
of its own wraps with the words around it. Each part of a `SpanStyle` falls back to the node's
style, and the attributes add to it, so a span can make text bold but not undo a bold node.

A span's colors are expressions, kept as written and evaluated when the node is painted, against
the color variables in scope at the node and with `current_bg()` and `current_fg()` meaning the node's
own background and color. That is why a span in `--primary` follows a theme change, or a
re-themed subtree, without the spans being set again; a canvas, whose cells hold concrete colors,
has to be redrawn for the same change. Setting spans that differ only in style repaints without a
relayout, since no style changes a glyph's width, and `set_text_content` sets plain text again.

A span is not a node, so it takes no listeners of its own. To act on a click in one, such as a
link, listen on the Text node or an ancestor and ask `doc.text_offset_at(ev.x, ev.y)` which node
and byte offset the click landed on. The offset falls in exactly one span's text, joined in
order, so finding the span is a matter of adding up their lengths. Only a glyph counts: a cell
past the end of a row, or one another node covers, has no offset.

## Wrapping text

A Text node or a multiline Input shows each line on one row unless `text_wrap` is `Wrap`:

```rust
let mut prose = Style::new();
prose.text_wrap(TextWrap::Wrap);
```

A wrapping line breaks into rows at the node's content width. It breaks after a run of
whitespace, and where one word is wider than a row, between graphemes, though never through a
wide glyph. The whitespace a row breaks after stays at the end of that row, even where it runs
past the edge, so a break after whitespace starts the next row with a word. That whitespace
belongs to the upper row for the cursor too: End on a row lands after it.

The no-break spaces (U+00A0, U+2007 and U+202F) are not whitespace to wrapping: the words they
join stay on one row, unless together they are wider than it. A row ending in one counts it in
its width.

The rows are only how a line is drawn. The text holds no break where a row ends, so copying a
selection across one gives the line back whole, and a selection, a click or a cursor offset
always means the same place in the content whatever width it was laid out at.

`tuidom::spans::wrap(&spans, width)` gives the rows a wrapping node would show, each as the spans
it holds, cut where it breaks. It is for text drawn through a viewport the app keeps itself, such
as a transcript laid out one row per line, which then wraps exactly as a Text node would.

A single-line Input ignores the property: it has one row by definition, and scrolls sideways
instead. `text_wrap` does not inherit unless set to `Inherit`, like every property.

## Metadata that does nothing

**Attributes** are the escape hatch for downstream data. They are string key/value pairs on
the node and affect neither layout nor paint, so they are where a component system stashes
what it wants to keep about a node:

```rust
doc.set_attr(node, "id", "submit-button")?;
let id = doc.attr(node, "id")?;
```

Keys cannot be empty. The engine stores attributes and otherwise ignores them — tuidom has
no selectors, so there is nothing for an `id` to be looked up by except your own code.

## Where to go next

- [Colors](colors.md) — OKLCH, variables, derivations, and the resolution order
- [Layout](layout.md) — flexbox, sizing, positioning, and centering in discrete cells
- [Architecture](architecture.md) — when resolution and layout actually run
