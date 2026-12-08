# Look and feel

The default theme in [`tuidom-components`](components.md) is a style of its own, taken from
opencode's terminal UI and dataverse's: a near-black screen, panels a step lighter, no box
borders, one purple accent, and text in three levels of brightness. Installing the theme gets
the components drawn that way. Laying an app out so that it reads the same way is up to the app,
and this guide covers that: which color goes where, how regions are set apart, how much space to
leave, and the screens opencode is built from, each as a sketch in `view!`.

Terms in **bold** are in the [glossary](GLOSSARY.md#components). The palette's variables and the
shape's options are listed in [what a theme holds](components.md#what-a-theme-holds); this guide
is about using them.

## Start from the default theme

```rust
use tuidom_components::{Theme, Toaster, install_theme};
use tuidom_ui::{App, view};

App::new(|| {
    install_theme(Theme::default());
    view! { Toaster { Shell {} } }
})
.run()
.await
```

`Theme::default()` is the dark **Palette** with the default **Shape**: flat surfaces,
comfortable density, and the **Accent Bar** marking focus and the selected row.
`Theme::light()` has the same roles on an off-white base, so an app that keeps to the roles
below gets a light version for nothing. Nothing in this guide names a concrete color; every
sketch uses variables, which is what lets the theme switch in place.

## Colors by role

Pick a color by what the thing is, never by what shade looks right next to it. The palette has
few roles, and the look depends on keeping to them.

### Three surfaces

| Level | Variable | For |
| --- | --- | --- |
| Base | `--background` | The screen: transcripts, forms, tables, anything that is the app's main content |
| Surface | `--card` | Regions that stand beside the content: a sidebar, a panel, a user's message |
| Elevated | `--popover` | What floats over the rest: modals, menus, dropdowns, the command palette, toasts |

Each level is one step off the one below, lighter in the dark palette and darker in the light
one. Most of the screen should be base. A surface is for a region the eye should treat as a
separate thing, and its fill is what does that, so a screen of nothing but `--card` boxes has no
separate things at all.

Two more fills sit between these. `--input` is a field's fill, the same step as `--popover`, which
is why opencode's prompt box stands out on the base. `--accent` is the highlighted row's fill, a
step above `--card`. Neither is for regions.

### Three text levels

| Level | Variable | For |
| --- | --- | --- |
| Primary | `--foreground` | What the user reads: content, labels, keys in a hint, headings |
| Secondary | `--muted-foreground` | What explains the content: descriptions, the action in a hint, metadata, placeholders, a path |
| Faint | `--faint-foreground` | What only separates: `·` between items, `›` in a path, rules |

Plain text takes `--foreground` without a style, through the document's
[default foreground](colors.md#the-default-foreground). Secondary text reads at 4.5:1 or more
on every surface, so a description or a value is fine there. Faint text is not: it is 3:1 on the
base, so never put anything in it that someone has to read.

Headings are primary and bold, not a color. opencode's sidebar heads "Context" in bold
`--foreground` with its values under it in muted, and its command palette heads each group the
same way.

### One accent

`--primary` is the only strong color: a purple that `--ring` shares. It marks where the user
is: the focused field's bar, the selected row's bar, the primary button. Beyond that, use it for
one or two words on a screen at most, such as the agent's name in opencode's status line. Each
use dilutes the rest; when titles, links, icons and borders all turn purple, the bar no longer
shows where focus is.

Text on a `--primary` fill takes `--primary-foreground`, which is the base color.

### Status colors

`--success`, `--warning` and `--destructive` say how something went, and nothing else: a toast's
tone, a failed row, a delete button, a field's error. Each is readable as text on the base. Use
them on the word or the mark that carries the status, as a `Label` tone or a table's `row_tone`,
not as a region's fill.

## Surfaces without borders

Regions are told apart by their fill and the space around them. opencode's session screen has no
lines in it: the transcript sits on the base, the sidebar on `--card`, the prompt on `--input`,
and that is enough to see three regions.

So the default shape frames buttons, fields, panels and modals with nothing. A box border costs
a cell on each side, draws attention to the frame instead of what is in it, and nested borders
quickly look like a form from another era. To split two regions, give one of them a surface fill
and leave a blank row or two columns between them; to group things inside a region, use a blank
row and a bold heading.

A line is still right where it carries information that fill cannot:

- Column rules in a `Table`, which keep cells under their headings.
- The divider of a `Split` the user drags: the line is the handle. A sidebar of fixed width needs
  no `Split` and so no line.
- A `Divider` between items of the same surface, a menu's separator, which have no fill of their
  own to differ by.
- A theme built for a terminal whose fills do not show, such as one with the root left
  transparent over a background far from the palette's. There a theme with
  `container: Surface::Bordered` is the honest choice.

Lines take `--border`, which is barely above the surfaces, so they read as structure, not as
content.

## The accent bar

The bar is a thin `┃` in the accent down the left edge of what is marked, in a column of its
own beside the marked thing's fill, on whatever is behind it, as opencode draws it. The components draw it
themselves: a focused text input, text area, select, combobox, button or tab, and the selected row of
a list, table, tree, menu, select list or the command palette. It sits in a column those keep
whether or not it shows, so nothing moves as focus or the selection does. In a list that has lost
focus the bar turns `--muted-foreground` over a `--muted` fill, so the selection stays visible
without claiming focus.

opencode also puts it where nothing is focused, such as down the user's messages in the
transcript. A box gets it as a left-only border, which `accent_bar()` returns:

```rust
use tuidom::style;
use tuidom::style::{Color, Style};
use tuidom_components::accent_bar;

fn marked(fill: &str) -> Style {
    let mut style = style! {
        flex_direction: column,
        border: (accent_bar()),
        border_color: --primary,
        background_clip: padding_box,
        padding: 1 2,
    };
    style.background(Color::var(fill));
    style
}
```

`background_clip: padding_box` keeps the fill out of the border's column, so the bar stands on
what is behind the box and the fill starts in the next column, a hair's gap from the line on
either side. The border takes that one column, and the box's content starts three cells in.
Content beside it that should line up, such as an assistant's reply under a user's message,
takes three cells of left padding. Where the box ends in a half-block bottom edge, as the
prompt does, the bar ends in `╹` with it.

Keep the bar for one thing per screen region: where input goes, or what the user said. A bar on
every card is a border again.

## Spacing

Spacing is in cells, and a cell is about twice as tall as it is wide, so the same count reads
twice as large vertically. Pad horizontally by twice what you pad vertically:
`padding: 1 2` in [`style!`](styling.md#the-style-macro), one row above and below, two columns at
each side. That is what flat panels and modals use at comfortable density, and what opencode's
sidebar, prompt and palette use. See [cells are not square](layout.md#cells-are-not-square).

- Between groups, a blank row: `gap: 1 0` on a column, or a group heading with a blank row above
  it. Not between every line; a group's own lines sit together.
- Between items in a row, two columns: hints in a footer, buttons in a row, `gap: 0 2`.
- Around the screen's main column, two columns at the sides and one row at the top.
- Inside a field or button, the component's own padding. Do not add more through `style`: a
  field wider than the others in its form looks like a mistake.

`Density::Compact` takes one column and no rows from containers and controls, for an app that
needs the rows more than the air.

Groups set side by side in a row, a form beside a column of toggles, wrap onto a new line when the
row is too narrow rather than squeezing: `flex_wrap: wrap` and `gap: 1 4` on the row, a blank row
between its lines and four columns between groups, and `flex_shrink: 0` on each group so it keeps
its width and moves down instead of cutting its contents. A screen with a sidebar is where this
shows first, since the sidebar takes 26 to 40 columns from the content.

## Layout patterns

Each sketch below uses only the components' current props and the engine's style properties. The
style helpers are written with `style!` and defined once:

```rust
use tuidom::style;
use tuidom::style::{Color, Style};

fn screen() -> Style {
    style! { width: 100%, height: 100%, flex_direction: row }
}

fn bold() -> Style {
    style! { bold: true }
}

fn muted() -> Style {
    style! { color: --muted-foreground }
}

fn group() -> Style {
    style! { flex_direction: column }
}
```

### The app shell

opencode's session screen is a row of two columns. The main column holds the content, which
grows, then the prompt, then a footer of hints, all on the base. The sidebar beside it is a
column of fixed width on `--card`, padded `1 2`, its groups a blank row apart:

```rust
#[component]
fn Shell() -> View {
    let draft = state(String::new());
    let messages = state(Vec::<Message>::new());
    view! {
        box {
            style: screen(),
            box {
                style: style! { flex_direction: column, flex_grow: 1, padding: 1 2 0 2, gap: 1 0 },
                Transcript { messages: messages.get() },
                Prompt { value: draft },
                StatusBar {
                    left: view! { text("~/repos/app") { style: muted() } },
                    right: fragment([
                        view! { text("6.7K (3%)") { style: muted() } },
                        view! { KeyHint { key: "ctrl+p".to_string(), label: "commands".to_string() } },
                    ]),
                    style: style! { padding: 0 },
                },
            },
            box {
                style: style! {
                    width: 40,
                    flex_shrink: 0,
                    flex_direction: column,
                    background: --card,
                    padding: 1 2,
                    gap: 1 0,
                },
                Label { text: "Greeting".to_string(), style: bold() },
                box {
                    style: group(),
                    Label { text: "Context".to_string(), style: bold() },
                    Label { text: "6,695 tokens".to_string(), tone: LabelTone::Muted },
                    Label { text: "3% used".to_string(), tone: LabelTone::Muted },
                },
            },
        }
    }
}
```

`StatusBar` has no fill, so it sits on the base as opencode's footer does; a `background` in its
`style` gives it one where an app wants a bar. Its own padding is two columns, which the main
column already gives here, hence `padding: 0`. The sidebar's values are muted and its headings
bold, so the eye finds the headings first. A sidebar the user should be able to hide is a branch
of an `if` on a signal, not a `Split`.

Which side a sidebar goes on depends on what it holds. One that navigates, the sections or
projects the user moves between, goes on the left, where the eye starts and where the
selection's bar already sits. One that tells about what the main column shows, as opencode's
context sidebar does, goes on the right. A screen with both puts them either side of the main
column.

When the sidebar's selected row already names where the user is, the page needs no title of its
own: put the app's name at the top of the sidebar in bold, with a muted subtitle under it if it
has one. A heading over a `List` or `Tree` in the sidebar sits flush with the sidebar's padding,
so it lines up with the rows' bar column, one column left of their text. Leave it there;
indenting it to the text would set it apart from the sidebar's other headings.

### The prompt box

opencode's prompt is a field on `--input` with the bar down its left, a blank row, and a status
line inside the same fill: the agent in the accent, `·` faint, the model in primary, the provider
muted. It grows with what is typed, up to a few rows, then scrolls. A `TextArea` is all of that:
`max_rows` lets it grow from `rows`, and its `footer` is drawn in its fill a blank row under the
text, so the bar runs down both. The fill starts with a blank row above the text and ends in a
half row under the status line, `▀` in the fill's color, as opencode's does, and the bar ends in
`╹` with it:

```rust
fn agent() -> Vec<Fact> {
    vec![
        Fact::new("Build").tone(LabelTone::Accent),
        Fact::new("Big Pickle").tone(LabelTone::Default),
        Fact::new("OpenCode"),
    ]
}

#[component]
fn Prompt(value: Signal<String>) -> View {
    view! {
        TextArea {
            value: value,
            rows: 1,
            max_rows: 6,
            placeholder: "Ask anything…".to_string(),
            submit_on_enter: true,
            on_submit: move |_| send(value),
            footer: view! { FactLine { facts: agent() } },
        }
    }
}
```

A prompt sends on Enter. `submit_on_enter` makes a plain Enter call `on_submit` instead of
breaking the line, and Alt+Enter, which every terminal reports, still breaks one; `send` is the
app's, taking the draft and clearing it.

The bar is the field's focus mark, so it shows while the prompt has focus, which in a screen
built around one is nearly always. A prompt may keep it on while focus is elsewhere, since it is
still where input goes: `bar: BarShown::Always` on the `TextArea` draws it whether focused or not,
and focus then shows by the cursor alone. A status line under a field works the same outside it: a
`FactLine`, one level per kind of information, never more than one fact in the accent.

### A centered welcome screen

Before there is anything to show, opencode centers a logo, the prompt and a line of hints in the
middle of the base, and nothing else:

```rust
#[component]
fn Welcome(value: Signal<String>) -> View {
    view! {
        box {
            style: style! {
                width: 100%,
                height: 100%,
                flex_direction: column,
                justify_content: center,
                align_items: center,
                gap: 1 0,
            },
            text("tuidom") { style: bold() },
            box {
                style: style! { width: 72, flex_direction: column },
                Prompt { value: value },
                box {
                    style: style! { justify_content: flex_end, gap: 0 2 },
                    KeyHint { key: "shift+tab".to_string(), label: "agents".to_string() },
                    KeyHint { key: "ctrl+p".to_string(), label: "commands".to_string() },
                },
            },
        }
    }
}
```

The hints line up with the prompt's right edge because they share its fixed-width column. A
logo drawn in block characters is text like any other; draw its strokes in `--foreground` and
its shadow in `--muted-foreground`, or as opencode does, half the word in each.

### An empty pane

A pane with nothing in it yet, no task picked or no results, says so in one muted line centered in
the pane, as dataverse does. Centered, the line reads as the pane's state; at the top-left it reads
as content that failed to load:

```rust
fn empty(message: &str) -> View {
    view! {
        box {
            style: style! { flex_grow: 1, justify_content: center, align_items: center },
            Label { text: message.to_string(), tone: LabelTone::Muted },
        }
    }
}
```

Say what would fill it, "No task selected", and, when a key does it, add the hint under it:
`n new task`. A hint names the key and what it does, as in a footer. When the key acts somewhere
else, such as on a list in another tab, say where in the action: `enter on a task opens it here`.
Leave out icons and borders.

### Tabs

`Tabs` draws its strip on whatever is behind it: the active tab on an `--accent` fill in primary
bold, the others in muted with no fill, as opencode's session tabs are. Put the strip at the top of
the region it switches, with the region's own padding, and keep tab names to a word or two:

```rust
view! {
    Tabs {
        tabs: vec!["Tasks".to_string(), "Details".to_string()],
        selected: tab,
        style: style! { flex_grow: 1, gap: 1 0 },
        match tab.get() {
            0 => { tasks_pane() },
            _ => { details_pane() },
        }
    }
}
```

Focus shows as the bar at the focused tab's left edge, in a column the tab keeps for it. A
sidebar list does the same job with more room per name, so prefer one once there are more than
five or six sections.

### The command palette

`CommandPalette` is already drawn the native way: a `--popover` panel over the dimmed screen,
the search row with `esc` at its right, a blank row, groups under bold headings, each command's
shortcut right-aligned and muted, and the bar on the highlighted command. An app gives it its
commands in groups, by putting a `heading` on the first command of each:

```rust
fn commands() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Switch session").hint("ctrl+x l").heading("Suggested"),
        MenuItem::new("New session").hint("ctrl+x n"),
        MenuItem::new("Open settings"),
        MenuItem::new("Queue prompt").hint("ctrl+x enter").heading("Prompt"),
        MenuItem::new("Rename session").hint("ctrl+r").heading("Session"),
        MenuItem::new("Compact session").hint("ctrl+x c"),
    ]
}

view! {
    CommandPalette {
        open: palette,
        commands: commands(),
        placeholder: "Search commands".to_string(),
        on_select: move |i: usize| run(i),
    }
}
```

Write shortcuts the way they are typed, lowercase with `+`: `ctrl+x l`. Put the few commands
people reach for first under a "Suggested" group. Bind `ctrl+p` to open it on the root, as
[the catalogue](components.md#containers) shows, and say so in the footer.

### Modals over the dimmed screen

A `Modal` dims everything behind it with a translucent `--background` and centers a `--popover`
panel padded `1 2`. Its contents follow the same rules as a screen: one bold title, body text in
primary, explanations muted, a blank row before the actions, and the actions at the end. A
footer of hints at the panel's bottom tells the keyboard user what Escape does:

```rust
view! {
    Modal {
        open: renaming,
        title: "Rename session".to_string(),
        on_submit: move |_| save(),
        style: style! { width: 60 },
        TextInput { value: name, placeholder: "Session name".to_string() },
        box {
            style: style! { justify_content: space_between, margin: 1 0 0 0 },
            box {
                style: style! { gap: 0 2 },
                KeyHint { key: "enter".to_string(), label: "save".to_string() },
                KeyHint { key: "esc".to_string(), label: "cancel".to_string() },
            },
            box {
                style: style! { gap: 0 2 },
                Button {
                    label: "Cancel".to_string(),
                    variant: ButtonVariant::Secondary,
                    on_press: move |_| renaming.set(false),
                },
                Button { label: "Save".to_string(), on_press: move |_| save() },
            },
        },
    }
}
```

The modal's `on_submit` is what makes the `enter save` hint true: Enter in any of its text
fields calls it, while Enter on a button still presses that button. Have it do what the primary
button does, checks included, and close the modal the same way. The buttons go at the right end,
the way out first and the primary last, so the primary is the rightmost thing in the panel; the
hints take the left. A modal with only a way out, such as one showing information, ends in a
single close button there.

One modal at a time. A second over the first dims the first too, and two dimmed layers make the
screen behind unreadable; if a modal needs a confirmation, replace its content or use
`ConfirmDialog` once the first has closed.

### A transcript

A transcript is a scrolling column on the base that follows its end. The user's messages are
marked boxes on `--card`; the replies are plain text on the base, indented to line up with the
user's text; metadata under a reply is a status line; anything collapsed is muted:

```rust
#[derive(Clone, PartialEq)]
enum Message {
    User { id: u64, body: String },
    Reply { id: u64, body: String, thoughts: usize, meta: String },
}

impl Message {
    fn id(&self) -> u64 {
        match self {
            Message::User { id, .. } | Message::Reply { id, .. } => *id,
        }
    }
}

fn message(message: Message) -> View {
    match message {
        Message::User { body, .. } => view! {
            box { style: marked("--card"), text(body.clone()) }
        },
        Message::Reply { body, thoughts, meta, .. } => view! {
            box {
                style: style! { flex_direction: column, padding: 0 3, gap: 1 0 },
                text(format!("+ {thoughts} thought")) { style: muted() },
                text(body.clone()) { style: style! { text_wrap: wrap } },
                FactLine {
                    facts: vec![Fact::new("Build").tone(LabelTone::Accent), Fact::new(meta.clone())],
                },
            }
        },
    }
}

#[component]
fn Transcript(messages: Vec<Message>) -> View {
    view! {
        Scrollable {
            style: style! { flex_grow: 1, min_height: 0, gap: 1 0, scroll_follow_end: true },
            each _, m in messages.get() key = m.id() {
                { message(m.clone()) }
            },
        }
    }
}
```

A blank row separates messages;
inside a reply the parts sit a blank row apart too, since each is its own kind of text. For a
reply in Markdown, `markdown_lines` lays it out as spans at the transcript's width; for very long
sessions, a [virtual list](reactive-ui.md#large-collections) of measured rows in place of
`each`.

A transcript whose items the user selects, to open a tool call or answer a question, marks the
selection as a list does, with the bar beside the selected item, muted while the transcript has
lost focus. The bar then means the selection alone: user messages drop it and are set apart by the
`--card` fill alone, so the transcript never shows two bars meaning different things.

### Toasts

Toasts float on `--popover` with a bar each side in their tone. Use them for what happened as a
result of something the user did elsewhere, such as a save or a finished task, and keep the
title to a few words:

```rust
toaster.show(Toast {
    title: "Session saved".to_string(),
    description: "Shared link copied".to_string(),
    tone: Tone::Success,
});
```

`Tone::Default` is for news with no status, `Success`, `Warning` and `Destructive` for how
something went. An error the user has to act on is not a toast: it goes next to what failed, as
a field's `error`, or in a modal if it stops the work.

## Key hints and status lines

Show the keys that matter on the screen in use, in a footer or under the field they act on. A
hint is the key bright and the action muted, `ctrl+p commands`, which is what `KeyHint` draws.
Hints sit two columns apart, with no separator; the gap is the separator.

- Spell keys as typed: lowercase, `+` between keys held together (`ctrl+p`, `shift+tab`), a space
  between keys pressed in turn (`ctrl+x l`), and names for the rest (`esc`, `enter`, `tab`).
- Two to four hints in a footer. The full list belongs in `KeyHelp` behind `?`, with a hint for
  that.
- Right-align hints that are about the whole screen, and put what says where the user is, a path
  or a title, at the left in muted, as opencode does with `~`. Where the screen already shows
  that, in a sidebar's selected row or a pane's heading, the left holds a muted fact about the
  whole screen instead, such as progress or the theme's name, or stays empty.

A status line, `Build · Big Pickle · 2.3s · 80.1 tok/s`, is several facts in a row separated by a
faint `·` with a space each side, which `FactLine` draws. Each fact takes the level its importance
calls for: usually the first in primary or, at most once, the accent, and the rest muted, which is
a `Fact`'s tone unless given one. Numbers that change belong at the end, so the start of the line
does not move. Wherever an app would join muted strings with `·` itself, a `FactLine` does it
with the separator at the right level.

A path inside a fact, `Engineering › Engine`, is one fact in parts, each part in its own tone, so
the `›` stays faint while the names are read:

```rust
Fact::new("Engineering")
    .tone(LabelTone::Default)
    .part(" › ", LabelTone::Faint)
    .part("Engine", LabelTone::Default)
```

A separator outside a status line is a `Label` with `LabelTone::Faint`.

## What not to do

- **Several accents.** Purple titles, a pink highlight and a teal link compete with the bar,
  and the user loses track of focus. One `--primary`; headings are bold, not colored.
- **Borders around everything.** A border around each region, and another around each field
  inside it, takes two cells per side per level and makes the frames the loudest thing on the
  screen. Use fill and space; keep lines for the cases above.
- **Status by color alone.** A red row means nothing to someone who cannot tell it from orange,
  or in a 16-color terminal. Say it in words too: `Failed`, `(blocked)`, a `✓` or `✗` before the
  label, and let the color add to that.
- **Body text in muted, or anything readable in faint.** Muted is for what explains; a
  paragraph in it reads as disabled. Faint is for separators only.
- **Fills for emphasis.** A colored box behind a word to make it stand out is a fill pretending to
  be a surface. Emphasize with bold or the text level.
- **Padding by eye.** `padding: 1 1` looks cramped at the sides, `2 2` swims vertically. Keep the
  two-to-one ratio, and the same values everywhere for the same kind of box.
- **Dimming twice.** A modal opened from a modal, or a drawer over a modal, dims the screen
  again.
- **Naming colors.** `Color::oklch(..)` in an app's style stops following the theme. Every color
  through a palette variable, `Color::var("--muted-foreground")`, switches with it.

## Where to go next

- [Components](components.md) — the theme's variables and shape, and every component's behavior
- [Styling](styling.md#the-style-macro) — the `style!` sugar the sketches use
- [Layout](layout.md) — flex in cells, and centering when the space is odd
- [Colors](colors.md) — how variables resolve, which is how a theme reaches each node
