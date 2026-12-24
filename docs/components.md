# Components

`tuidom-components` is a themed component library on [`tuidom-ui`](reactive-ui.md): buttons,
inputs, containers, feedback, menus and virtualized data views, all styled from one theme.
Terms in **bold** are defined in the [glossary](GLOSSARY.md#components).

Each component's rustdoc lists its props and keys. This guide covers what they share: how the
theme reaches them, how to restyle them, and the conventions they follow. Two examples show
them in use: `examples/showcase.rs` presents each component on its own, and
`examples/tracker.rs` is a small app built from them. How to lay out an app so that it reads in
the theme's style, with opencode's screens as sketches, is in [look and feel](look-and-feel.md).

## Setup

The components are used from `tuidom-ui` templates, so an app depends on both:

```toml
[dependencies]
tuidom-components = "0.1"
tuidom-ui = "0.1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

Engine types such as `Style` and `KeyCode` come from `tuidom_ui::tuidom`, as described in the
[reactive UI setup](reactive-ui.md#setup). The code below writes `tuidom::` for that path; it works
as written with `use tuidom_ui::tuidom;`, or with a dependency on `tuidom` itself.

The `markdown` feature, on by default, adds `MarkdownView`. `time` and `chrono`, both off, convert
between `Date` and those crates' dates.

## Installing a theme

Call `install_theme` once in the `App` body, and wrap the app in a `Toaster` if anything will
show toasts:

```rust
use tuidom_components::{Theme, Toaster, install_theme};
use tuidom_ui::{App, view};

App::new(|| {
    install_theme(Theme::default());
    view! { Toaster { Screen {} } }
})
.run()
.await
```

`install_theme` declares the palette as document color variables, points the document's
default foreground at `--foreground`, sets the terminal background assumption, paints the
root, and provides the theme to every component below. Without it, components still mount,
but every color they reference is an undeclared variable.

`Theme::default()` is the dark palette with the default shape. `Theme::light()` is the light
one.

## What a theme holds

A **Theme** is a palette, a shape, and whether the root is painted.

The **Palette** holds twenty-six colors, one per variable components reference: `--background`
and `--foreground`, `--card`, `--popover`, `--primary`, `--secondary`, `--muted`, `--accent`,
`--destructive`, `--success`, `--warning`, `--border`, `--input` and `--ring`, with a
`*-foreground` partner for those that text sits on, `--faint-foreground`, and `--chart-1` to
`--chart-5` for chart series. The names follow shadcn's theme variables; `--faint-foreground`,
`--success` and `--warning` are additions.

The dark and light palettes are the library's own style, after opencode's:

- Three surface levels, each a step off the one below it: `--background` the base, `--card` for
  panels, `--popover` for what floats (modals, menus, dropdowns, toasts). In the dark
  palette the base is near-black and each level is lighter; in the light one the base is
  off-white and each level is darker. The surfaces carry a faint violet tint over a neutral base.
  With flat fills nothing else sets a popup apart from what it covers, so the steps are wide
  enough to see.
- Three text levels: `--foreground` for body text, `--muted-foreground` for hints, labels and
  descriptions, and `--faint-foreground` for separators and anything meant to recede. Muted text
  stays at 4.5:1 or more against every surface, so it is readable where body text is; faint text
  is not meant for anything that has to be read.
- One strong color, a purple `--primary`, which `--ring` and `--chart-1` share: the main action,
  the selection and focus. Text on it, `--primary-foreground`, is the base color. `--accent` is
  not a second strong color but the highlighted row's fill, a step above `--card`. A filled
  `Destructive` button's label is `--primary-foreground` too: the dark base reads on the red at
  5.6:1, where `--foreground` was 2.5:1.
- `--destructive`, `--success` and `--warning` are tuned to sit with the purple and to read as
  text on the base.

shadcn's neutral palettes, which these replaced, are not kept: nothing used them by name, and
every variable added for the native style would have needed values in them too.

The **Shape** is the rest of the look:

- `border`, the charset bordered surfaces and lines such as dividers draw with. It stands in
  for a corner radius.
- `button`, `field` and `container`, each a **Surface**: how buttons, fields and containers
  are framed, with a border, with [half-block edges](styling.md#half-block-edges), or not at
  all. A border takes a cell on each side; half-block edges take none. Fields are the text
  input, the select trigger and the list a select or menu opens; containers are panels and
  modals.
- `density`, a **Density**: how much padding sits inside controls, compact or comfortable.
- `focus`, a **FocusMark**: how a focused component shows it, by a bar down its left edge,
  recoloring its edge to `--ring`, underlining its label, or swapping its colors. A half-block
  button's edges are part of its fill, so a ring shifts the whole button 20% toward
  `--foreground` instead. Where there is no edge at all, a ring tints a field's fill toward
  `--ring`, swaps a button's colors, puts a slider's thumb on a `--ring` cell, gives a menu bar
  trigger an `--accent` fill, and tints a tab toward `--foreground`. It never recolors text: the
  ring is chosen to stand out as an edge, not to be read.
- `row`, a **RowHighlight**: how a list, table, tree, menu, popup list or command palette draws
  its selected row. `Fill` changes the row's colors: `--accent` and its foreground, or `--muted`
  while a list, table or tree is not focused. `Bar` puts the bar at the row's left edge over the
  same fill and leaves the text in `--foreground`, so it stays as bright as the rows around it.

The **accent bar** is a thin purple stroke, `┃`, centered in a column of its own. It is drawn
as a left-only border under `background_clip: padding_box`, so the fill stops short of it and the
bar stands on whatever is behind the row or field. Every row or field keeps that column whether it
is marked or not, blank when it is not, so nothing moves as focus or the selection does. Where a
half-block bottom edge ends the box, as under a text area, the bar ends in `╹`. A flat field at
comfortable density starts its text two columns into its fill, and a flat text area has a blank
row above its text and ends its fill in a half row, `▀`, as opencode's prompt does. On a focused field it is `--ring`; on a focused button it is `--ring` too,
except on a filled variant, where it takes the label's color, since the purple would vanish on
a primary button. On a selected row it is `--primary`, or `--muted-foreground` while the list,
table or tree is not focused. Popup rows put it in their left padding column, so their text sits
where the fill look draws it; a list, table or tree has no padding there and gains a column.
`accent_bar()` returns the bar as a `Border`, for an app to draw down a box of its own with a
`border_color` and `background_clip: padding_box`, such as a user's message in a transcript.

`FocusMark::Bar` belongs to flat fields, flat buttons and tabs. A bordered or half-block field or
button rings instead, and so does everything else with a focus mark (checkboxes, sliders, the
menu bar, and the rest), since a bar beside a one-cell control reads as a separator rather than a
mark. A tab draws it in its left padding column, over the `--accent` fill when it is the active
tab and over `--muted` when it is not, so the bar always sits at the edge of a fill.

The default shape is flat: buttons, fields and containers are fills with no border or edges,
so structure comes from the surface levels, and the rounded charset shows only in lines such as
dividers. Density is comfortable, and focus and the selected row are both marked with the bar,
after opencode's prompt and command palette. A flat panel or modal at comfortable density has a
row of padding above and below its content and two columns at each side; compact keeps
one column and no rows.

Theme, palette and shape are plain structs, so a variant of the default is a struct update.
They may gain fields, so end a literal of one in `..Default::default()` or another base, such as
`..Palette::light()`:

```rust
use tuidom_components::{Shape, Surface, Theme};

let theme = Theme {
    shape: Shape { container: Surface::Bordered, ..Shape::default() },
    ..Theme::default()
};
```

**RootBackground** decides whether the root is filled with `--background`. `Transparent`
leaves the terminal's own background showing. The document still assumes the palette's
background is behind it, since derived colors and blending need some background to work
against, so it only looks right when the terminal's background is close to the palette's.

## Switching and scoping

`install_theme` returns the theme as a signal. Setting it restyles everything in place:

```rust
let theme = install_theme(Theme::dark());
// in a key handler
theme.set(Theme::light());
```

Nothing remounts. Components never name a concrete color, only variables, so redeclaring the
variables recolors them through the engine's [color variables](colors.md#color-variables), and
they read the shape from context through a signal.

A **ThemeScope** re-themes one subtree. It declares its theme's palette on its own box,
shadowing the outer one, and provides its theme to the components inside:

```rust
use tuidom::style::Color;

fn filled() -> Style {
    let mut style = Style::new();
    style.background(Color::var("--background"));
    style
}

view! {
    ThemeScope {
        theme: Theme::light(),
        style: filled(),
        Panel { title: "Preview", Label { text: "Light inside" } },
    }
}
```

The scope paints nothing by itself, so text inside sits on whatever is behind it. A palette that
differs in lightness from the outer one usually wants the scope to fill itself with
`--background`, as above.

## How components use the palette

Unstyled text takes the document's
[default foreground](colors.md#the-default-foreground), which `install_theme` sets to
`Color::var("--foreground")`. That is evaluated at each node against the nearest declaration.
So a container that wants different plain text inside it redeclares `--foreground` for its
subtree. A `Panel` points it at `--card-foreground`, and a modal at `--popover-foreground`.
Plain `text(..)` inside either gets the right color with no style.

Every component takes a `style` prop, merged over its own style with
[`Style::merge`](styling.md#layering-one-style-over-another). Whatever the prop sets wins and
whatever it leaves unset keeps the component's value, so adjusting one property never means
restating the rest:

```rust
fn wide() -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(40));
    style
}

view! { TextInput { value: name, style: wide() } }
```

`Button` also takes `focus_style`, `active_style` and `disabled_style`, which merge over its
look in those [pseudo-states](styling.md#pseudo-states).

## Popups and the palette

`Popover`, `Select`, `Combobox`, `Menu`, `Tooltip`, `Modal` and the toasts draw over everything, so they mount
through a [portal](reactive-ui.md#portals) under the document root. Color variables follow the
node tree, so a palette declared by a `ThemeScope` around the field does not reach a list
mounted under the root. Each popup therefore declares the nearest theme's palette on its own
root node. A select inside a light scope opens a light list over a dark screen.

`Popover` is the shared surface for content opened beside a node or at a screen cell. Mount it
while open, and unmount it in `on_dismiss` after Escape or a press outside. It traps focus by
default, returning focus to where it was on close and consuming an outside press. With
`trap_focus: false`, it leaves focus alone and the outside press reaches its original target.
A trapping popover can let some outside presses through instead: with
`pass_through: vec![MouseButton::Right]`, a right press that dismisses it goes on to what is under
the pointer, so a right press elsewhere can open another context menu there. That needs
`on_dismiss` to unmount the popover, since a press on content that is still inert is consumed.
`Menu`, `Select` and `Combobox` use it for their lists; `Tooltip` shares its placement and theme handling
without taking focus or dismissing on a press.

These surfaces use [adaptive placement](layout.md#adaptive-placement): they try their preferred
side, flip when the other side shows more, and shift across that side to stay on screen when they
fit. If neither side fits, they remain next to the target and the terminal clips the excess.

```rust
let open = state(false);
view! {
    box {
        Button { label: "More", on_press: move |_| open.set(true) },
        if open.get() {
            Popover {
                placement: PopoverPlacement::Cell { x: 8, y: 3 },
                on_dismiss: move |_| open.set(false),
                box { focusable: true, text("More actions") },
            }
        },
    }
}
```

## Keyboard conventions

The components share a few rules, so they combine without fighting over keys:

- A composite control is one [tab stop](focus-and-selection.md#keyboard-navigation) and moves
  inside itself with the arrows. Lists, trees, tables and a split's divider take focus as a
  whole. Radio groups and tabs focus each option on its own, so hovering one shows the focus
  mark on it; only the selected one is a tab stop, and Enter or Space selects the focused one.
- At its end, a control gives the arrow back. Up on a list's first row, or Right on the last
  tab, moves focus on as spatial navigation would, instead of doing nothing.
- An open menu or select list holds the keyboard. Up and Down move its highlight, as hovering a row does,
  Enter or Space picks, and Escape or a press outside closes it. Focus goes back to the control
  that opened it. A list longer than its limit, eight options in a select, scrolls to keep the
  highlight in view.
- A list filtered by typing, in a combobox or the command palette, keeps focus in its filter input.
  Up, Down and Enter work from there. Hovering a row still focuses it, so typing a character,
  Space or Backspace while one is hovered edits the query and puts focus back in the input.
  `Suggestions` goes further for an input the app owns: its rows never take focus, so the
  pointer only highlights them.
- A modal traps focus until it closes, then gives it back.
- Hovering focuses, so tooltips show on hover as well as focus.
- A control's own text is [not selectable](focus-and-selection.md#text-that-cannot-be-selected),
  so a click that wobbles a cell still clicks. Labels, panels, list and tree rows and table cells
  stay selectable.

A key handler on the document root still sees keys typed into a `TextInput`, because key
events bubble. The examples skip their shortcuts when the key's target is an input.

## Focus from the app

A component with one focusable node takes two props for focus. `focus_ref` is bound to that
node, so the app can focus it or read it:

```rust
let field = node_ref();
view! {
    Button { label: "Edit", on_press: move |_| field.focus() },
    TextInput { value: name, focus_ref: field },
}
```

`autofocus: true` focuses the node once, when the component is mounted. A later change of the
prop does nothing, and a component that is disabled at that moment is passed over. A
`FilePicker` hands both props to its tree. `RadioGroup`, `SegmentedControl` and `Tabs` focus
their items one by one, so they take `autofocus` only, for the selected item, which is where
Tab would land.

A focus trap opens before its children mount, so `autofocus` inside a `Modal`, `Drawer` or
trapping `Popover` takes the focus the trap would have given its first focusable node. Closing
it gives focus back as before. Of two components with `autofocus` mounted together, the last one
mounted wins. A component counts as mounted after those inside it, so a `Scrollable` or `Tabs`
with `autofocus` wins over a field within it. A row of a virtual list is mounted again each time it
is scrolled back into view, so one with `autofocus` takes the focus again then, from wherever it
is.

## The catalogue

### Primitives

`Button` calls `on_press` on a click, Enter or Space. Its `variant` sets the colors:
`Primary`, `Secondary`, `Destructive`, `Outline`, or `Ghost`. `Label` is a line of text in a
`tone`: default, muted, faint for what only separates, the accent for a word or two that marks
where the user is, or `--success`, `--warning` or `--destructive` for a status. `Divider` is a
line in `--border` across its container, in either orientation.

`FactLine` is a status line, `Build · Big Pickle · 2.3s`: a row of `Fact`s with a faint `·`
between them, each in its own tone, muted unless given one:

```rust
view! {
    FactLine {
        facts: vec![
            Fact::new("Build").tone(LabelTone::Accent),
            Fact::new("Big Pickle").tone(LabelTone::Default),
            Fact::new("2.3s"),
        ],
    }
}
```

A fact can be made of parts with their own tones, added with `part`, so a path keeps its
separator faint while its names are read: `Fact::new("Engineering").tone(LabelTone::Default)`,
then `.part(" › ", LabelTone::Faint)` and `.part("Engine", LabelTone::Default)`.

```rust
view! {
    Button {
        label: "Delete",
        variant: ButtonVariant::Destructive,
        on_press: move |_| remove(),
    }
}
```

### Inputs

Inputs are bound to the caller's signals through [bound signal props](reactive-ui.md#bound-signals):
the component writes the signal as the user edits, and a write to the signal updates the
component.

```rust
let name = state(String::new());
let submitted = state(false);
let subscribe = state(true);
let plan = state(0_usize);
let size = state(1_usize);
let language = state(None::<usize>);
let notes = state(String::new());
let volume = state(40.0);

view! {
    box {
        TextInput {
            value: name,
            label: "Name",
            placeholder: "Ada Lovelace",
            error: if submitted.get() && name.get().is_empty() {
                "Required".to_string()
            } else {
                String::new()
            },
        },
        Checkbox { checked: subscribe, label: "Subscribe" },
        RadioGroup { options: plans(), selected: plan },
        Select { options: sizes(), selected: size, label: "Size" },
        Combobox {
            options: languages(),
            selected: language,
            label: "Language",
            placeholder: "Pick a language",
        },
        TextArea { value: notes, rows: 4, label: "Notes" },
        Slider { value: volume, step: 5.0 },
    }
}
```

`TextInput` binds a `String` and can mask it for passwords, and Enter in it calls `on_submit`.
`TextArea` binds one too, over several lines. `Checkbox` binds a `bool`, and so does `Switch`, which takes the same props and
draws a knob that sits right while on and left while off. `RadioGroup` binds an index into its
options. `Select` binds an `Option` of one, `None` while nothing is chosen, when it shows its
`placeholder`. `SegmentedControl` binds an index too. It draws a few short options as one bar
with the selected one filled, and Left and Right move the selection, as in a tab strip. It keeps
its width in a row too narrow for it rather than cutting its labels, so the row has to wrap or
give the room elsewhere. `Slider` binds an `f64` between `min` and `max`, snapped to `step`. Each
takes `disabled`.

`NumberInput` binds an `f64` too, as a text field. Up and Down add or take `step`, and typed
text is read on Enter or when the field loses focus: a number outside `min` and `max` is clamped
into them, and anything that is not a number goes back to the last value. Reading it only then
lets a user type through text that is not yet a number, such as `-` or `1.`, without it being
thrown away. The value is shown with as many decimals as `step` has, which hides the drift of
adding 0.1 repeatedly. Enter then calls `on_submit`, and the enclosing modal's after it, so both
find the number typed in the signal.

`Calendar` binds a `Date` and shows its month: a header with `‹` and `›` to turn the page, the
weekday names from `week_start`, Monday unless set, and six weeks of days, those of the months
either side muted. The arrows move the selection a day or a week, PageUp and PageDown a month, and
Home and End to the ends of its week; moving past the month's edge turns the page with it. Enter,
Space or a click picks a day, calling `on_pick`. `min` and `max` mute the days outside them and
keep the selection between them. `today` is drawn bold, and it is a prop because a `Date` has no
time zone: only the app knows which day it is where its user is. It takes `disabled`.

`DatePicker` is the field for one. It binds an `Option<Date>`, `None` until a day is picked, shows
it as `YYYY-MM-DD` or `placeholder`, and opens a calendar in a popover on the field's day, else on
`today`. Picking a day fills the field and closes it, and Escape closes it unchanged.

`Date` is the crate's own, since the standard library has none: a year, month and day, with the
weekday and adding days or months, and `Display` and `FromStr` in `YYYY-MM-DD`. The `time` and
`chrono` features, both off by default, add conversions with `time::Date` and
`chrono::NaiveDate`. Theirs convert into it with `From`, and it converts back with `TryFrom`,
since its year range is wider than either's.

`Combobox` is a select whose options are filtered by typing. It binds an `Option<usize>`, `None`
until something is picked, and shows `placeholder` until then. Its list opens with a filter input
at the top, and typing a character into the closed field opens it with that character already
typed. Matches are ranked: the start of the option, then the start of a word, then the initials of
its words, then the query unbroken anywhere, then its letters in order. Case and spaces are
ignored. The ranking is public as `fuzzy::rank`, for an app filtering a list of its own, and
`fuzzy::matches` gives one label's tier. Escape or a press outside closes it without changing the selection, so the value is
always one of the options.

`TextArea` is `rows` tall, three unless set, and a container that stretches it shows more, with
its text kept at the top. Enter breaks the line, and Up and Down stay inside it, holding still on
the first and last line, so Tab is how the keyboard leaves it. With `submit_on_enter: true` a
plain Enter calls `on_submit` instead, and Enter with a modifier breaks the line: Alt+Enter, which
every terminal reports, or Shift+Enter where the terminal tells it apart. That is a chat prompt's
behavior. Ctrl+Enter is not offered as the other way round, since most terminals report it only
under the kitty keyboard protocol. Lines [wrap](styling.md#wrapping-text) at its width, and
content past the visible rows scrolls to keep the cursor in view, and with the wheel. Once there
are more lines than rows a bar shows in its last column, which is kept free for it so it covers
no text. With `wrap: false` lines run on, and the content also scrolls sideways to follow the
cursor.

Given a `max_rows` above `rows`, a `TextArea` starts `rows` tall and grows a row at a time as its
lines do, wrapped lines counted, up to `max_rows`, then scrolls; deleting shrinks it again. Its
`footer` slot is drawn inside the field's fill under the text, a blank row below it at
comfortable density, so a status line or hints share the field's surface and its focus bar. With
both, it is opencode's prompt box, as [the guide](look-and-feel.md#the-prompt-box) shows. That bar
is the area's focus mark, shown while it has focus; `bar: BarShown::Always` keeps it on whether
focused or not (not while disabled), for a prompt that is always where input goes, and focus is
then shown by the cursor. Under a theme whose fields draw no bar, it changes nothing.

#### Vim mode

With `vim: true` a `TextArea` edits the way vim does. It mounts in normal mode, where keys are
commands and printable keys never type, and `vim_mode`, a `Signal<VimMode>`, is two-way: it shows
the current mode (`Normal`, `Insert`, `Visual` or `VisualLine`) for the app to draw, say in the
`footer`, and writing it switches the mode. Tab and Shift-Tab
still move focus.

Normal mode has the motions `h j k l`, `w b e`, `0 ^ $`, `gg` and `G`, and Enter or `+` for the
first non-blank of the next line. `j` and `k` move by logical line, not by wrapped row, and keep
their column across short lines. The arrow keys, Home, End and Backspace act as `h j k l`, `0`,
`$` and `h`, and Delete as `x`. A count goes in front of a motion or a command (`3w`, `2dd`), and
a count before an operator multiplies the motion's own (`2d3w` takes six words). `d`, `c` and `y`
take a motion, and doubled (`dd`, `cc`, `yy`) work on whole lines; `D` and `C` go to the line's
end, and `x` deletes the character under the cursor. `i a I A o O` start inserting, `r` replaces
characters, `p` and `P` paste, `u` undoes and Ctrl-r redoes, and `v` and `V` start a character or
line selection that the motions extend and `d`, `y` or `c` act on. Text objects, `f` and `t`,
the `.` repeat and `gj` and `gk` are not there.

Yanks, deletes and changes, `x` included, write the system clipboard through
`copy_to_clipboard`, so what is cut in the area can be pasted elsewhere in the terminal. `p` and
`P` paste from a copy the area keeps itself, since a terminal's clipboard cannot be read back
reliably. A copy taken by a line command pastes as whole lines, below or above the current
one, and any other pastes after or before the cursor.

The area keeps its own undo history: each normal-mode command is one step, and so is each
stretch of typing in insert mode, together with the `c`, `o` or `O` that began it. The cursor is
a block in normal and visual mode and a bar in insert mode, and in normal mode it rests on a
character and never past the end of a line.

Escape leaves insert and visual mode. In insert mode the area takes it, so a
[`Modal`](#containers) around it stays open; in normal mode with nothing pending it is left
alone and closes the modal as it would without vim. Enter in normal mode submits when
`submit_on_enter` is set and otherwise moves to the next line, and in insert mode it is as in
any area.

`TextInput`, `TextArea`, `Select` and `Combobox` take an optional `label`, drawn in bold on the
row above the field and muted while it is disabled. A click on the label focuses the field.
Below the field they take a `description` in `--muted-foreground` and an `error` in
`--destructive`, which takes the description's place while it is set, so a field with a
description does not grow when it turns invalid. An error also marks the field's edge in
`--destructive`, or tints a flat field's fill toward it, though a focus ring still shows on a
focused field. Each of the three is left out while empty, and a message longer than the field's
row is cut rather than widening it.

The field never decides it is invalid: the caller derives `error` from its own signals, as in the
example above, which shows it only after a first submit. Since the field is always mounted in
the same column box, an error appearing or going while the user types leaves the field, its
focus and its cursor alone. Layout properties in `style` apply to the field inside that box, and
the field grows to fill the box when its container stretches it.

### Containers

`Panel` is a titled surface in `--card`. `Split` divides its space between `first` and `second`
at a `ratio` the user can drag or move from the keyboard. `Tabs` draws a strip of tab names
over its children, with no fill of its own: the active tab on `--accent` in bold `--foreground`,
the others muted. `disabled` blocks the strip and mutes it, and leaves the content as it was. It
does not swap the children itself, so pick the pane with a `match`:

```rust
view! {
    Tabs {
        tabs: vec!["Tasks".to_string(), "Details".to_string()],
        selected: tab,
        match tab.get() {
            0 => { { tasks_pane() } },
            _ => { { details_pane() } },
        }
    }
}
```

`Modal` centers a panel over a dimmed, inert screen while its `open` signal is true. The panel
is filled with `--popover` rather than `--card`, which over the dimmed base would be barely a
step apart. Escape or
a press outside closes it unless `dismissible` is false, and calls `on_dismiss`. Setting `open` to
false from code does not, so `on_dismiss` tells a dismissal apart from the app closing it. A
modal's `on_submit` makes its content a form: Enter in a `TextInput` or `NumberInput` inside it,
or a plain Enter in a `TextArea` with `submit_on_enter`, calls it, after the field's own
`on_submit`. Other controls keep their Enter, so Enter on a button presses that button and nothing
else. The modal does not close itself on a submit; the handler decides, as it would for the matching
button. A modal is never larger than the screen: content that can shrink, such as a `Scrollable` given
`min_height(0)` in a panel given the same, scrolls instead of pushing the panel's edges off.

`Drawer` is a modal against an `edge` of the screen, `size` cells deep and the full length of
the edge, and it behaves as a modal does in every other way, `on_submit` included. The two share
their code, so a change to how a modal traps focus or closes reaches both.

`ConfirmDialog` is a modal asking a yes-or-no question: a `title`, a `message` that wraps within
50 cells, and a cancel and a confirm button. It calls `on_result` once each time it is answered,
with `true` for confirm and `false` for cancel, Escape or a press outside. Focus starts on cancel,
so an Enter pressed in passing never confirms, and `destructive` draws the confirm button in
`--destructive`:

```rust
ConfirmDialog {
    open: confirming,
    title: "Delete task?",
    message: "It is removed for good.",
    confirm_label: "Delete",
    destructive: true,
    on_result: move |confirmed| if confirmed { delete() },
}
```

`Accordion` is a column of `sections`, each a title that opens the content under it, with the
open indices in the `open` set the app binds. `content` builds a section's content by index when
it opens, as a list's `render` builds a row, and a closed section's content is unmounted, as a
tab's pane is when another tab is picked. `single` closes the others when one opens.

`CommandPalette` is a modal holding a list of `MenuItem` commands filtered by typing, ranked as a
combobox's are. Its search row shows `esc` at the right, a blank row sits under it, and each
command's hint, its shortcut, is right-aligned in `--muted-foreground` in the same column as that
`esc`, staying muted on the highlighted row under the bar. Commands are grouped by giving the
first of each group a `heading`, drawn in bold with a blank row above it, as in opencode's
palette; while a query is typed the matches are ranked across groups, so the headings are left
out. Picking one closes it and calls `on_select` with the command's index in `commands`, which
headings do not shift. It keeps one size as the matches narrow, room for ten commands, so the
input does not move; `style` resizes it. Opening it is up to the app, usually from a key handler on the
root:

```rust
let palette = state(false);
doc.on_key_press(doc.root(), move |key| {
    if key.code == KeyCode::Char('p') && key.modifiers == KeyModifiers::CONTROL {
        palette.set(true);
    }
})?;
view! {
    CommandPalette {
        open: palette,
        commands: vec![
            MenuItem::new("New task").hint("n").heading("Tasks"),
            MenuItem::new("Quit").hint("ctrl+q").heading("App"),
        ],
        on_select: move |i: usize| run(i),
    }
}
```

`Suggestions` is the same filtered list for an input the app owns, such as a `/` command menu
under a text area or completions under a field. The palette and a combobox own their filter
input; here the input is the app's, keeps focus, and goes on taking what is typed, while the
list floats below it, ranked against the `query` the app passes. While it is open, Up, Down,
Enter and Escape pressed in the input are the list's: they move the highlight, pick, and call
`on_dismiss`. Rows do not take focus, so the pointer highlights them through
[`on_pointer_move`](events.md#pointer-moves) instead, and a click picks one. Opening and closing
are the app's, through `open`:

```rust
let value = state(String::new());
let field = node_ref();
let frame = node_ref();
let query = derived(move || value.with(|v| v.strip_prefix('/').map(str::to_string)));
view! {
    box {
        ref: frame,
        TextInput { value: value, focus_ref: field },
    },
    Suggestions {
        items: commands(),
        query: query.get().unwrap_or_default(),
        open: query.get().is_some(),
        anchor: frame,
        input: field,
        on_select: move |i: usize| run(i),
        on_dismiss: move |()| value.set(String::new()),
    },
}
```

`input` takes the `focus_ref` of a `TextInput` or `TextArea`, or a bare `input` of the app's.
While the list is open its keys are not the field's: Enter picks without submitting the field or
the modal around it, or breaking a line, and Escape leaves vim's mode as it was. A `focus_ref` is
bound to the text inside the field's frame, so `anchor` is a box around the field, which puts the
list along the field's edge.

The keys are `SuggestionKeys`, bound like `ListKeys`: `keys` on one list, or one provided as
context for a subtree. Each of `up`, `down`, `choose` and `dismiss` takes any number of keys, so
Tab can choose and Ctrl-n and Ctrl-p move; a `choose` key with nothing highlighted is left to the
input, so Tab still moves focus on when nothing matches. `highlight` binds the highlighted item, as
its index in `items`, for an app that acts on it itself: the list writes it as the highlight moves
and follows the app's writes. A hint is a shortcut unless `hints: SuggestionHints::Descriptions` says it
describes the item: a description starts at one column after the labels, and a word from it finds
the item, ranked after every label match by `fuzzy::rank_with_hints`. The list is never wider than
the screen, or `max_width`; a hint that does not fit is cut and ends in `…`, and every row is one
line.

For a list of its own, an app can rank with `fuzzy::rank`, the ranking all three share, or
`fuzzy::rank_with_hints` to search a second, weaker field.

`Scrollable` is a focusable area that scrolls its children along one axis, with keyboard
scrolling; it needs a size from its style or its container. A form inside one works from the
keyboard as it would unscrolled: Tab goes past the area to the first field, and every field
Tab or an arrow focuses is scrolled into view, through the engine's
[keyboard navigation](focus-and-selection.md#keyboard-navigation).

### Feedback

`Spinner` turns on the engine clock while mounted. Its glyph is in `--primary` unless `tone` says
otherwise, and its label takes the color and text attributes of its `style`. `SnakeSpinner` is a snake of `snake_len`
cells sliding along a track of `track_width`, one step every `step`, waiting `right_pause` steps
at the right and `left_pause` at the left, with a gradient from a dim tail to a head in `color`
(`--primary`). It is one frames node holding the whole cycle as span frames, so it repaints at
its step pace only while mounted, and a changed prop sets new frames on the same node.
`ProgressBar` fills a track to a `value`
from 0 to 1, in a `tone`. `Badge` is a short label on a fill of its `tone`, with its text in
whichever of black or white reads better there; it takes no focus. `Tooltip` shows a line of text beside its children while focus is
inside them.

Toasts go through the `Toaster` wrapped around the app. A component body reads the handle with
`use_toaster`, and a handler shows a toast through it:

```rust
let toaster = use_toaster();
view! {
    Button {
        label: "Save",
        on_press: move |_| {
            if let Some(toaster) = toaster {
                toaster.show(Toast::new("Saved").tone(Tone::Success));
            }
        },
    }
}
```

A handler can also call `use_toaster` itself, since it sees the context of the place its element
is mounted in. Code in a spawned task can't, so a task takes the handle with it. A toast is drawn the same way under every shape: `--popover` with a bar down each
side in its tone, `width` cells wide (40 unless set) with its text wrapped.

The toasts form a tower in the `Toaster`'s `placement`, one of the four corners or the middle
of the top or bottom edge, and the top-right corner unless set. The newest sits nearest the
screen's edge and the toasts already there move along to make room. A toast shows for four
seconds unless `Toast::duration` says otherwise, or until clicked, then leaves the way it came,
and the ones behind it close the gap. One made `persistent()` stays until it is clicked or
dismissed.

`show` returns a `ToastId`. `dismiss(id)` slides that toast out, and `update(id, toast)` changes
it where it is and starts its time again, such as when the work it reports has finished:

```rust
let id = toaster.show(Toast::new("Uploading").persistent());
// Later:
toaster.update(id, Toast::new("Uploaded").tone(Tone::Success));
```

Both do nothing for a toast that is gone or on its way out.
Only the three nearest the edge are shown; the rest wait, invisible but still counting down,
for those ahead to leave.

The tower follows svelte-sonner's expanded stack, but its motion is shaped by whole cells. A
vertical slide of a few rows shows each row as a step, so toasts in a corner slide in from the
screen's side instead, where crossing their width moves them a cell or more every frame, and
a centered tower, with no side to come from, fades in from a row past its edge. The tower
moving along is a few rows too, so it is kept short.

### Navigation

`Breadcrumbs` draws a path, `home › src › view`, its `›` in `--faint-foreground`, and calls
`on_select` with the index of a part clicked or entered. The last part is where the user is, so it is not a link. The links are one
tab stop, on the last of them, since one level up is the likeliest move, and Left and Right walk
along them.

`Pagination` binds a page index over `pages` and draws `‹ 1 … 4 5 6 … 20 ›`: the first page,
the last, and the pages either side of the current one. A gap of exactly one page shows that
page instead of `…`, which would take as much room. It is a single focusable control rather than
a row of focusable numbers, so Left and Right step a page without walking focus across numbers
that move as the page changes. It takes `disabled`.

`Menu` is a button that opens a list of items and reports the chosen one's index through
`on_select`. Items can carry a key hint, be disabled, or have a separator or a heading drawn
above them. A separator or heading belongs to an item, so it shifts no index. Every list drawn
from `MenuItem`s takes them alike: menus, the menu bar, context menus, suggestions and the
command palette:

```rust
fn file_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("New").hint("n"),
        MenuItem::new("Redo").disabled(),
        MenuItem::new("Quit").hint("q").separated(),
    ]
}

view! { Menu { label: "File", items: file_items(), on_select: move |i: usize| run(i) } }
```

`MenuBar` puts several menus in a row and moves between them. Each `MenuBarMenu` is a label and
its items, and one `on_select` reports the menu's index and the item's:

```rust
let menus = vec![
    MenuBarMenu::new("File", file_items()),
    MenuBarMenu::new("Help", vec![MenuItem::new("Keys")]).disabled(),
];

view! { MenuBar { menus: menus, on_select: move |(menu, item): (usize, usize)| run(menu, item) } }
```

The bar is one tab stop. Left and Right move between its triggers, and Down, Enter or Space opens
one. While a menu is open, Left and Right open its neighbour instead, and so does hovering or
pressing another trigger, as in a desktop menu bar. A disabled menu, or one with no items, is
skipped. The pointer half rests on the engine's
[hover outside](focus-and-selection.md#a-hover-outside-the-context): the open list traps focus, so
the other triggers are inert and only hear the pointer through it.

`ContextMenu` wraps content and opens its items over it on a right press, with the list's corner
at the pressed cell. Shift-F10, or the Menu key where the terminal reports it, opens the list
below the focused node inside instead. `on_open` hears the pressed or focused node before the
list shows, so the items can depend on what was pressed; with no items, nothing opens:

```rust
let items = state(Vec::new());
view! {
    ContextMenu {
        items: items.get(),
        on_open: move |_| items.set(actions_for(selected.get())),
        on_select: move |i: usize| run(i),
        Table { /* ... */ },
    }
}
```

The list behaves as `Menu`'s, and the innermost context menu takes the press, so one nested in
another opens alone. A right press while the list is open closes it and goes on to what is under
the pointer, opening a menu there if that is inside a context menu. This is `Popover`'s
`pass_through`, set for the right button. A right press keeps any text selection, so an item can
act on it, and in a `List`, `Table` or `Tree` it selects the row first, so the actions can read
the component's `selected`.

`StatusBar` is a row across its container with a `left` and a `right` slot, and `KeyHint` draws a key
and what it does: the key in bold `--foreground`, the action in `--muted-foreground`, as
opencode's footer does (`ctrl+p commands`). Plain text in the bar stays `--foreground`, so an app
mutes what is secondary itself, a path or a provider name, and draws any `·` between items in
`--faint-foreground`. The bar does not pin itself, so make it the last child of a full-height
column. It has no fill, so it sits on the background behind it as opencode's footer does; a
`background` in its `style` makes it a bar.

A bar too narrow for both sides makes room in a fixed order. The left side is cut to `left_min`
columns (20 unless given) first, ending in a muted `…`; then `KeyHint`s placed directly in
`right` are hidden whole, the lowest `priority` first (0 unless given; among equal ones the later
hint goes first), until the left at that minimum fits beside the rest; only then is the left cut
further. Other content in `right` is never hidden, and a hint on the left or nested in another box
is cut with its side. So give the hints an app most needs, quit and help, the highest priority;
widening the bar brings the others back.

`KeyHelp` is a modal listing the keys an app takes, in titled groups with each group's keys
right-aligned, bold in `--foreground` over muted descriptions. A group is built a key at a time:

```rust
KeyGroup::new("App")
    .key("ctrl+p", "commands")
    .key("q", "quit")
```

The groups sit side by side while they fit, wrap below each other when they do not, and scroll
when even that is too tall. Binding the key that opens it, `?` in the showcase, is up to the app.

### Data

`List`, `Tree` and `Table` show large collections through a
[virtual list](reactive-ui.md#large-collections): only the rows in view exist. They share their
keys: Up and Down move the selection, PageUp and PageDown a screenful, Home and End to either
end, and the view scrolls as little as needed to keep the selection visible. It does so however
the selection moves: an app writing `selected`, for a search or to pick a row that just arrived,
scrolls it into view too, even when the row arrives in the same batch. Enter calls
`on_activate`. To scroll, their `style` must bound their height: a fixed height, or flex grow
with `min_height(0)` on every flexible column between them and a definite height (see
[minimum and maximum sizes](layout.md#minimum-and-maximum-sizes)). One left unbounded grows to
its full length. It still mounts only the rows on screen, but it cannot scroll itself, so
keeping the selection in view is up to whatever scrolls it.

A `List` asks its parent for each row as it scrolls into view:

```rust
view! {
    List {
        count: 100_000,
        selected: item,
        render: move |i| text(format!("Item {i}")).into(),
        style: grow(),
    }
}
```

A `Tree` takes `TreeNode`s and binds the set of expanded ids and the selected id. Right and Left
expand and collapse, or move to the first child and to the parent.

A table's rows and a tree's nodes can carry a status in their text color, a `LabelTone`: a
table asks `row_tone` for each row, as it asks `cell` for each cell, and a `TreeNode` is built
with `.tone(..)`. `Warning` marks a row needing attention, `Muted` a stale or finished one. The
selected row drops its tone for the selection's text color, since a status color on the accent
fill could be unreadable.

A column made with `Column::new(title, width).grow()` takes the room the other columns leave:
`width` is its minimum, and several growing columns share the room evenly. The table keeps one
cell free at its right edge, where the scrollbar draws and the last resize line sits. In a table
narrower than its columns a growing column is its minimum, and the rows scroll sideways as
usual. Given `widths`, a growing column's entry is its minimum.

`cell_spans` gives a cell as `Span`s, each in its own colors, beside `cell`; a cell it returns
no spans for is `cell`'s text, so spans can be given for one column only. Spans are cut with `…`
and padded to the column as text is. On the selected row their colors and backgrounds are
dropped, so the row draws in the selection's colors, as `row_tone` is.

A list or table fetched a page at a time can ask for the next page when the view nears the end.
`on_reach_end` is called when the view comes within `end_within` rows of the last, none unless
given, however it got there: the wheel, Page keys, the selection, or a scroll from code. It is
called once per approach, and again only after the view has moved out of that range or `count`
has changed, so a page that arrives and still leaves the end in view asks for the next one, and a
server with no more rows is asked once. A list shorter than its view calls it once laid out; an
empty one never does.

A node's `detail` (`TreeNode::detail`) is drawn muted after its label. `TreeNode::label_spans`
and `detail_spans` draw either of them in several styles instead, such as a path with its folders
faint or counts of lines added and removed. A span with no color takes the one the plain text
would have, so an uncolored label span follows the node's `tone` and the selected row's text
color; a colored span keeps its own, selected or not. The one exception is `--foreground`, which
is also what `LabelTone::Default` is: it is the row's text color, so a span or mark in it follows
the row's tone and selection. `label` stays the node's plain text.

A node's `mark` is drawn between its marker and its label, followed by a space:
`TreeMark::text("●", LabelTone::Success)` for a status dot, `TreeMark::Spans` for anything in
spans, or `TreeMark::Spinner(LabelTone::Accent)` for a node at work. The mark keeps its own
colors: the node's `tone` and the selected row's text color don't reach it, except where it is
in `--foreground` as above. A spinner turns while its row is in view and isn't restarted by new
`nodes` that keep it in the same tone.

A tree's children can also arrive when a node is first opened, for contents that are slow to
find or too many to list up front. A node built with `.expandable(true)` shows `▸` with no
children yet, and the tree calls `on_expand` with its id when it opens it; the app puts the
children into `nodes`, and until it does the open node is labelled `loading…`. The tree cannot
tell a node whose children have not arrived from one that has none, so once a node turns out to
be empty the app clears `expandable`, and it shows as a leaf. `on_expand` is called only when
the tree opens a node, not when the app writes `expanded`.

`FilePicker` is a tree over the file system built that way. Given a `root` folder, it lists
folders first, then files, each by name, and reads a folder when it is first opened. Enter on a
file calls `on_pick` with its path, and Enter on a folder opens or closes it; with
`mode: PickMode::Folder` files are left out and Enter picks the folder instead. `.` shows names
starting with a dot, Backspace moves the root up a folder, and a line above the tree shows the
selected path. A folder that cannot be read shows why, such as `(permission denied)`, in place
of its contents. The picker sits inline, so an app wanting a dialog puts it in a `Modal`.

Folders come from a `source`, the local disk unless given. Anything that implements
`FileSource`, one async `list` of a folder's entries, can stand in for it, such as another
machine's folders over the app's own connection:

```rust
use tuidom_components::{FileEntry, FileSource, async_trait};

struct Remote(Client);

#[async_trait]
impl FileSource for Remote {
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String> {
        self.0.list(folder).await.map_err(|err| err.to_string())
    }
}

view! { FilePicker { root: PathBuf::from("/srv"), source: Arc::new(Remote(client)), on_pick } }
```

A listing ready the moment it is asked for, as the local disk's always is, shows at once, which
also means a local folder is read on the event task and one on a slow network mount holds the
screen until it is read. One that is not ready is awaited on a Tokio task, with the folder
labelled `loading…` meanwhile, and unmounting the picker aborts it. The picker sorts what the
source returns. Paths are taken apart by this machine's rules, so a source should name its
folders the way this machine would.

An entry may carry a `detail`, drawn muted after its name (a folder's git branch, a file's size);
build entries with `FileEntry::new(name, path, dir)` and `.detail(..)`, since `FileEntry` is
`#[non_exhaustive]`. A folder that cannot be read shows why beside its name, as a leaf. Given
`selected: Some(signal)`, the app reads and writes the selected path; a path written under the
root opens the folders above it, and one not shown moves the selection to the first row. Given
`expanded: Some(signal)`, a `HashSet<PathBuf>`, it reads and writes the open folders the same way:
what the signal holds when the picker is mounted starts open, and a folder added under the root is
read and shown open, though the folders above it stay as they are. The set is kept when the root
changes, so folders outside it are open again once the root covers them. Given
`picker_ref: Some(picker)` for a `picker` made with `file_picker_ref()`, `picker.refresh(folder)` reads one folder again, keeping what is
open and selected, which also retries a folder that failed. A path written while a folder above
it is being read, for the first time or again, is held until the listing arrives, so an app that
made an entry calls `refresh` on its folder and then writes `selected`. `keep_root: true` leaves
the root fixed and passes Backspace on.

A `Table` takes `Column`s of fixed widths and asks for each cell's text by row and column:

```rust
view! {
    Table {
        columns: vec![Column::new("PID", 6), Column::new("Name", 14)],
        count: processes.with(Vec::len),
        cell: move |(row, column): (usize, usize)| text_at(row, column),
        selected: process,
        style: grow(),
    }
}
```

Each of them can also mark rows for a bulk action, apart from the selected one, given a
`marked` set to write into: indices for a list or table, ids for a tree.

```rust
let picked = state(HashSet::new());
view! { List { count, selected: item, marked: Some(picked), render, style: grow() } }
```

A marked row shows a `✓` in a two-cell column at its start, in a table before the first column
and scrolling sideways with it, in a tree before the indentation. Space marks or unmarks the
selected row. Shift with any key that moves the selection marks every row from where the Shift
run started to the selection, keeping the marks from before the run, so shrinking the range
unmarks only what it added. Ctrl-A marks every row shown, and Escape clears the marks while there
are any, then passes on, so a dialog's Escape still closes it. Ctrl+click marks or unmarks a
row and Shift+click marks up to it, though many terminals keep Shift+click for their own text
selection and never report it. A plain click moves the selection and leaves the marks alone.

The marks are the app's to keep true. An index names a row by position, so when the rows change
underneath it, as when a filter changes, clear or remap the set. A tree's ids stay valid, and a
node marked under a collapsed parent stays marked.

A `Table` can show and change a sort, given `sort`, a `Signal<Option<Sort>>` naming the sorted
column and its direction. Only columns built with `Column::sortable()` take part. The sorted
column's title ends in `▲`, or `▼` while descending, cut shorter to make room so the column keeps
its width. A click on a sortable title sorts by it, smallest first, and a second click flips it;
there is no third state, so returning to the unsorted order is the app's to offer. While the
table is focused, `s` moves the sort to the next sortable column, wrapping around, and Shift-`s`
flips it. An app binding `s` on the root does not get it while a sortable table has focus.

The table does no sorting itself. It only knows each cell's text, which would mean asking for
every cell and comparing numbers as text. The app reads the sort and gives `cell` and `count`
its rows in that order:

```rust
let by = state(None);
let order = derived(move || sorted_indices(&rows.get(), by.get()));
view! {
    Table {
        columns: vec![Column::new("PID", 6).sortable(), Column::new("Name", 14).sortable()],
        count: order.with(Vec::len),
        cell: move |(row, column): (usize, usize)| text_at(order.with(|o| o[row]), column),
        selected: process,
        sort: Some(by),
        style: grow(),
    }
}
```

The selection and marks are row indices, so after a new order they name other rows, as they do
after a filter. Clear or remap them when the sort changes.

Given `widths`, a `Signal<Vec<u16>>`, the columns can be resized with the mouse: dragging the
line after a title in the header resizes that column, and the last column gets a line after its
title for the same purpose. The column follows the pointer, but never narrower than three cells.
Column `i` is `widths[i]` wide, or its own `Column::width` while the vector is shorter, and a
drag writes the new width there. The app owns the signal, so keeping it outside a tab, or
saving it, keeps the widths. There are no resizing keys, since a table has no focused column to
resize.

A cell is asked for again when a signal its closure read changes, so a table over a signal
updates in place. Text wider than its column is cut short with `…`, and the header follows the
rows when they scroll sideways.

A table sits on a [virtual grid](reactive-ui.md#large-collections), so only the columns in
view exist, in the header as well as the rows, and a table can be as wide as it is long. Left
and Right scroll it a column at a time. When it cannot scroll further that way, or its columns
all fit, the key is left to focus navigation, as Up is on the first row.

Every key named above for a list, tree or table is a default. A `ListKeys` binds others: each
action, from `up` and `half_page_down` to `mark_all`, `sort_flip` and `expand`, takes a list of
keys with the modifiers held. Provided with `provide_context`, it sets the keys of every list,
tree and table mounted beneath, the `FilePicker`'s tree among them; passed as `keys`, it sets one
collection's, winning over the context. Both are read when the collection mounts. `ListKeys`
and `SuggestionKeys` may gain fields, so end a literal of either in `..Default::default()` or
another base.

```rust
let plain = |c| vec![(KeyCode::Char(c), KeyModifiers::empty())];
provide_context(ListKeys {
    up: plain('k'),
    down: plain('j'),
    first: plain('g'),
    last: plain('G'),
    half_page_down: vec![(KeyCode::Char('d'), KeyModifiers::CONTROL)],
    half_page_up: vec![(KeyCode::Char('u'), KeyModifiers::CONTROL)],
    ..ListKeys::default()
});
```

A binding needs exactly its modifiers, except that a character binding ignores Shift, since the
letter's case already says whether it was held: `G` matches however the terminal reports it.
Shift added to a move bound to any other key extends the marks, as Shift with Down does, unless
another binding names that key with Shift. The default leaves the half-page moves unbound. A
move at the first or last row is still left unhandled, so binding `j` and `k` in the document's
[`FocusKeys`](focus-and-selection.md#keyboard-navigation) as well carries focus on past the ends.

`CodeView` shows `count` lines of code with their numbers in a gutter, each drawn from the
[spans](styling.md#text-in-several-styles) `line` returns for it. Highlighting is the caller's: a
highlighter returns a line's tokens as spans in colors of its choosing, and plain code a single
`Span::plain`. Colors from the palette, such as `--primary` for keywords, follow the theme. The
gutter cannot be selected, so copied code leaves the numbers behind. Lines are not wrapped, as
in a log, and the keys scroll it as they scroll a log. Left and Right, or a sideways wheel,
scroll the code sideways while the gutter stays put. They go as far as the widest line in view
needs, so the limit is worked out from the lines on screen rather than from every line, which
would mean calling `line` for all of them; the shift stays when shorter lines scroll into view.

`MarkdownView` lays out a Markdown `source`, parsed with pulldown-cmark behind the crate's
`markdown` feature, which is on by default. Headings, paragraphs that wrap with their emphasis
and links styled as spans, code blocks, quotes, lists with their numbers and task boxes, rules and
tables are laid out as rows at the view's width by `markdown_lines`, below, and struck text is
struck through. Only the rows in view are mounted, so a long document costs little, and they are
laid out again when the width or the source changes. The view fills its parent's width unless
its `style` sets one, since it cannot size itself to rows that depend on its width. A
click on a link calls `on_link` with its destination as written, leaving the app to open it, load
another document, or ignore it. From the keyboard, the view is one tab stop with its links after
it: once it is focused, Tab moves through them in order, marking the current one with the theme's
focus mark and scrolling it into view, Enter follows it, and Tab past the last moves focus on. The
links are not focusable nodes, since a link is a span inside a row's one Text node, so the view
keeps track of which one the keyboard is on and forgets it when focus leaves. Up, Down, PageUp,
PageDown, Home and End scroll it. Mounting only the rows in view limits selection: a selection
loses its start once that row scrolls out, so text is selected within the rows on screen.
Lines in a code block are not wrapped: one wider than the view is cut, with no ellipsis and no
sideways scroll.

`markdown_lines(source, width)` gives the same document as the rows it takes at a width, each a
`MarkdownLine` of spans, for an app drawing Markdown through a viewport of its own, such as a
transcript whose messages are Markdown. Paragraphs wrap as a wrapping Text node would, through
the engine's [`spans::wrap`](styling.md#wrapping-text), and quotes and lists become a prefix on
each row of what they hold. Each line also carries its links: their bytes in the line's text,
their destination, and their number in the document, which a link wrapped onto a second row keeps,
so a click found with `link_at` and keyboard movement between links both work from the lines alone.
The rows are worked out again for a new width, since wrapping depends on it.

A table wider than the width has its columns shrunk and its cells wrapped, with an empty row
between its rows when one of them wrapped; a table that fits is drawn as before. Each column keeps
up to 12 cells or its longest word, and when the columns cannot shrink to that, each row is stacked
as `Header: value` lines, the rows an empty row apart. No table text is cut, and links keep their
numbers.

`LogView` shows `count` lines, each `line(i)`, one row apiece, with nothing selected. It keeps
the newest line in view through the engine's
[`scroll_follow_end`](scrolling.md#following-the-end), so it follows while scrolled to the bottom
and stops when scrolled up. While it is stopped, a `↓ N new lines` row at its bottom counts
what arrived since; clicking it or pressing End follows again. Up and Down scroll it a line,
PageUp and PageDown a screenful, and Home goes to the top. Lines are not wrapped: one wider than
the log is cut at the edge, which keeps every row the same height so the log can be virtualized
without measuring. `line` runs when a line scrolls into view and is not asked again, since a
log's lines do not change once written.

```rust
LogView {
    count: lines.with(Vec::len),
    line: move |i: usize| lines.with(|lines: &Vec<String>| lines[i].clone()),
    style: grow(),
}
```

## Where to go next

- [Look and feel](look-and-feel.md) — laying an app out in the theme's style
- [Reactive UI](reactive-ui.md) — signals, templates and the component model underneath
- [Colors](colors.md#color-variables) — how variables resolve, which is how themes reach nodes
- [Styling](styling.md#layering-one-style-over-another) — the merge every `style` prop uses
