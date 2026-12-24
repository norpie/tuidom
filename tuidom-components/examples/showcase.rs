//! Every component in `tuidom-components`, a section per sidebar entry, under a switchable theme.
//!
//! Tab / Shift+Tab   — move focus (hovering focuses too)
//! Up / Down         — switch sections while the sidebar is focused
//! Enter             — send the prompt; alt+enter breaks a line in it
//! Enter / Space     — press a button, toggle a checkbox or switch, open or pick in a select, combobox or menu
//! Enter             — break a line in the notes, where Up and Down stay inside and Tab leaves
//! Typing            — filter a combobox's options or the command palette's commands
//! Arrows            — move a radio selection, a slider, a list's highlight, a tab, or a split
//! PageUp / PageDown, Home / End — move through a list, tree, or table, or scroll the log
//! End               — follow the log's newest line again, as does clicking its count
//! Space, Shift+arrows — mark rows of the list; ctrl+a marks them all and Escape clears them
//! Left / Right      — collapse or expand a tree node while the tree is focused
//! Left / Right      — scroll the table a column at a time while it is focused
//! Mouse drag        — move the split's divider
//! Right press       — open the context menu in Navigation
//! . / Backspace     — show hidden files, or move up a folder, in the file picker
//! ctrl+p            — open the command palette
//! Click a toast     — dismiss it
//! Click a field's label — focus the field
//! t                 — switch between the dark and light themes (outside a text field)
//! ?                 — list the keys (outside a text field)
//! q                 — quit (outside a text field)

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::spans::{Span, SpanStyle};
use tuidom::style;
use tuidom::style::{Color, Length, Style};
use tuidom_components::{
    Accordion, Badge, Breadcrumbs, Button, ButtonVariant, Checkbox, CodeView, Column, Combobox,
    CommandPalette, ConfirmDialog, ContextMenu, Date, DatePicker, Divider, DividerOrientation,
    Drawer, DrawerEdge, Fact, FactLine, FilePicker, KeyGroup, KeyHelp, KeyHint, Label, LabelTone,
    List, LogView, MarkdownView, Menu, MenuBar, MenuBarMenu, MenuItem, Modal, NumberInput,
    Pagination, Panel, ProgressBar, RadioGroup, Scrollable, SegmentedControl, Select, Slider,
    Spinner, Split, StatusBar, Suggestions, Switch, Table, Tabs, TextArea, TextInput, Theme, Toast,
    Toaster, Tone, Tooltip, TooltipSide, Tree, TreeNode, VimMode, accent_bar, install_theme,
    use_toaster,
};

use tuidom_ui::{
    App, Callback, Children, Signal, View, component, derived, effect, fragment, node_ref, spawn,
    state, text, use_document, view,
};

fn screen() -> Style {
    style! { width: 100%, height: 100%, flex_direction: row }
}

/// The sections down the left, on a surface of their own as opencode's sidebar is.
fn sidebar() -> Style {
    style! {
        width: 26,
        flex_shrink: 0,
        flex_direction: column,
        background: --card,
        padding: 1 2,
        gap: 1 0,
    }
}

/// The current section over the footer, on the base.
fn main_column() -> Style {
    style! {
        flex_direction: column,
        flex_grow: 1,
        min_width: 0,
        padding: 1 2 0 2,
        gap: 1 0,
    }
}

fn section() -> Style {
    style! { flex_direction: column, flex_grow: 1, min_height: 0, gap: 1 0 }
}

fn row() -> Style {
    style! { gap: 0 2 }
}

fn groups() -> Style {
    style! { gap: 1 4, align_items: flex_start, flex_wrap: wrap }
}

fn column(width: u16) -> Style {
    style! { flex_direction: column, width: (Length::Cells(width)) }
}

fn form(width: u16) -> Style {
    style! { ..column(width), gap: 1 0 }
}

fn sized(width: u16) -> Style {
    style! { width: (Length::Cells(width)) }
}

fn grow() -> Style {
    style! { flex_grow: 1 }
}

/// Grows into the height its column has left, and no further. A column item otherwise floors at
/// its content, and the data views below are as tall as every row they hold.
fn fill() -> Style {
    style! { flex_grow: 1, min_height: 0 }
}

fn heading() -> Style {
    style! { bold: true }
}

fn wrapped() -> Style {
    style! { text_wrap: wrap }
}

fn stack() -> Style {
    style! { flex_direction: column }
}

fn spaced() -> Style {
    style! { flex_direction: column, gap: 1 0 }
}

fn styled(apply: fn(&mut Style)) -> Style {
    let mut style = Style::new();
    apply(&mut style);
    style
}

fn sections() -> Vec<String> {
    [
        "Prompt",
        "Buttons",
        "Inputs",
        "Containers",
        "Feedback",
        "Navigation",
        "Data",
        "Text",
    ]
    .map(String::from)
    .to_vec()
}

fn section_index(name: &str) -> usize {
    sections().iter().position(|s| s == name).unwrap_or(0)
}

fn plans() -> Vec<String> {
    ["Free", "Pro", "Team"].map(String::from).to_vec()
}

/// Nothing while the field is empty, so the error waits until something is typed.
fn password_error(password: &str) -> String {
    match password.chars().count() {
        1..8 => "Needs at least 8 characters".to_string(),
        _ => String::new(),
    }
}

fn languages() -> Vec<String> {
    [
        "Ada",
        "C",
        "C#",
        "C++",
        "Clojure",
        "COBOL",
        "Dart",
        "Elixir",
        "Erlang",
        "F#",
        "Fortran",
        "Go",
        "Haskell",
        "Java",
        "JavaScript",
        "Julia",
        "Kotlin",
        "Lua",
        "OCaml",
        "Perl",
        "PHP",
        "Python",
        "Ruby",
        "Rust",
        "Scala",
        "Swift",
        "TypeScript",
        "Zig",
    ]
    .map(String::from)
    .to_vec()
}

/// "Go to" each section, then the theme, then the app's own commands, each group under a heading.
fn palette_commands() -> Vec<MenuItem> {
    let mut commands: Vec<MenuItem> = sections()
        .into_iter()
        .enumerate()
        .map(|(i, section)| {
            let item = MenuItem::new(format!("Go to {section}"));
            if i == 0 {
                item.heading("Sections")
            } else {
                item
            }
        })
        .collect();
    commands.push(MenuItem::new("Switch theme").hint("t").heading("Theme"));
    commands.push(MenuItem::new("Open modal").heading("App"));
    commands.push(MenuItem::new("List keys").hint("?"));
    commands.push(MenuItem::new("Quit").hint("q"));
    commands
}

/// A field that suggests a command once it starts with `/`, keeping focus while it does.
#[component]
fn SlashField() -> View {
    let value = state(String::new());
    let field = node_ref();
    let frame = node_ref();
    let query = derived(move || value.with(|v| v.strip_prefix('/').map(str::to_string)));
    view! {
        box {
            style: form(20),
            text("Command") { style: heading() },
            box {
                ref: frame,
                TextInput { value: value, focus_ref: field },
            },
            Label { text: "Type / for commands", tone: LabelTone::Muted },
            Suggestions {
                items: palette_commands(),
                query: query.get().unwrap_or_default(),
                open: query.get().is_some(),
                anchor: frame,
                input: field,
                on_select: move |i: usize| {
                    let label = palette_commands().get(i).map(|item| item.label.clone()).unwrap_or_default();
                    value.set(format!("/{label}"));
                    field.set_cursor(label.len() + 1);
                },
                on_dismiss: move |()| value.set(String::new()),
            },
        }
    }
}

fn periods() -> Vec<String> {
    ["Daily", "Weekly", "Monthly"].map(String::from).to_vec()
}

fn trail() -> Vec<String> {
    ["home", "projects", "tuidom", "src", "view"]
        .map(String::from)
        .to_vec()
}

/// The keys listed by `?`, a shorter form of the module docs above.
fn key_groups() -> Vec<KeyGroup> {
    vec![
        KeyGroup::new("Anywhere")
            .key("tab", "move focus")
            .key("ctrl+p", "command palette")
            .key("t", "switch theme")
            .key("?", "this list")
            .key("q", "quit"),
        KeyGroup::new("Collections")
            .key("↑/↓", "move, or switch sections")
            .key("pgup/pgdn", "a screenful")
            .key("home/end", "either end")
            .key("space", "mark a row")
            .key("ctrl+a", "mark all"),
        KeyGroup::new("Controls")
            .key("enter/space", "press or toggle")
            .key("←/→", "tabs, segments, pages")
            .key("↑/↓", "step a number")
            .key(".", "hidden files")
            .key("backspace", "folder up"),
        KeyGroup::new("Prompt")
            .key("enter", "send")
            .key("alt+enter", "new line"),
    ]
}

fn sizes() -> Vec<String> {
    ["Small", "Medium", "Large", "Extra large"]
        .map(String::from)
        .to_vec()
}

/// A bold caption over `children`, the way each section labels what it shows.
#[component]
fn Group(title: String, #[prop(default)] style: Style, children: Children) -> View {
    let frame = derived(move || {
        let mut frame = style! { flex_direction: column, flex_shrink: 0 };
        frame.merge(&style.get());
        frame
    });
    view! {
        box {
            style: frame.get(),
            Label { text: title.get(), style: heading() },
            { children },
        }
    }
}

/// One entry of the Prompt section's transcript.
#[derive(Clone, PartialEq)]
enum Message {
    User {
        id: usize,
        body: String,
    },
    Reply {
        id: usize,
        body: String,
        words: usize,
    },
}

impl Message {
    fn id(&self) -> usize {
        match self {
            Message::User { id, .. } | Message::Reply { id, .. } => *id,
        }
    }
}

fn opening() -> Vec<Message> {
    vec![
        Message::User {
            id: 0,
            body: "What does this section show?".to_string(),
        },
        reply(
            1,
            "opencode's main screen, built from the components: a transcript on the base, your \
             messages on a surface with the bar down their left, and the prompt under it. Nothing \
             answers here; type something and the reply is an echo.",
        ),
    ]
}

fn reply(id: usize, body: &str) -> Message {
    Message::Reply {
        id,
        body: body.to_string(),
        words: body.split_whitespace().count(),
    }
}

/// The user's message on `--card` behind the accent bar.
fn user_message() -> Style {
    style! {
        flex_direction: column,
        flex_shrink: 0,
        border: (accent_bar()),
        border_color: --primary,
        background_clip: padding_box,
        background: --card,
        padding: 1 2,
    }
}

/// A reply on the base, three cells in so its text lines up with the user's past the bar.
fn reply_style() -> Style {
    style! { flex_direction: column, flex_shrink: 0, padding: 0 3, gap: 1 0 }
}

fn agent() -> Vec<Fact> {
    vec![
        Fact::new("Build").tone(LabelTone::Accent),
        Fact::new("Echo").tone(LabelTone::Default),
        Fact::new("tuidom"),
    ]
}

fn message(message: Message) -> View {
    match message {
        Message::User { body, .. } => view! {
            box { style: user_message(), text(body.clone()) { style: wrapped() } }
        },
        Message::Reply { body, words, .. } => view! {
            box {
                style: reply_style(),
                Label { text: "+ 1 thought", tone: LabelTone::Muted },
                text(body.clone()) { style: wrapped() },
                FactLine {
                    facts: vec![
                        Fact::new("Build").tone(LabelTone::Accent),
                        Fact::new("Echo"),
                        Fact::new(format!("{words} words")),
                    ],
                },
            }
        },
    }
}

/// A narrow column beside the transcript, as opencode's session sidebar.
fn context_column() -> Style {
    style! {
        width: 24,
        flex_shrink: 0,
        flex_direction: column,
        background: --card,
        padding: 1 2,
        gap: 1 0,
    }
}

fn prompt(messages: Signal<Vec<Message>>, draft: Signal<String>) -> View {
    let send = move || {
        let body = draft.get().trim().to_string();
        if body.is_empty() {
            return;
        }
        draft.set(String::new());
        messages.update(|messages| {
            let id = messages.len();
            messages.push(Message::User {
                id,
                body: body.clone(),
            });
            messages.push(reply(id + 1, &format!("You said: {body}")));
        });
    };
    let characters = move || {
        messages.with(|messages| {
            messages
                .iter()
                .map(|m| match m {
                    Message::User { body, .. } | Message::Reply { body, .. } => {
                        body.chars().count()
                    }
                })
                .sum::<usize>()
        })
    };
    view! {
        box {
            style: style! { flex_grow: 1, min_height: 0, gap: 0 2 },
            box {
                style: style! { flex_direction: column, flex_grow: 1, min_width: 0, gap: 1 0 },
                Scrollable {
                    style: style! { flex_grow: 1, min_height: 0, gap: 1 0, scroll_follow_end: true },
                    each _, m in messages.get() key = m.id() {
                        { message(m.clone()) }
                    },
                },
                TextArea {
                    value: draft,
                    rows: 1,
                    max_rows: 6,
                    submit_on_enter: true,
                    on_submit: move |_| send(),
                    placeholder: "Ask anything…",
                    footer: view! { FactLine { facts: agent() } },
                    style: style! { flex_shrink: 0 },
                },
            },
            box {
                style: context_column(),
                Label { text: "Showcase", style: heading() },
                box {
                    style: stack(),
                    Label { text: "Context", style: heading() },
                    Label {
                        text: format!("{} messages", messages.with(Vec::len)),
                        tone: LabelTone::Muted,
                    },
                    Label { text: format!("{} characters", characters()), tone: LabelTone::Muted },
                },
            },
        }
    }
}

fn buttons(last: Signal<String>) -> View {
    view! {
        box {
            style: section(),
            Group {
                title: "Variants",
                box {
                    style: row(),
                    Button { label: "Save", on_press: move |_| last.set("Save".to_string()) },
                    Button {
                        label: "Cancel",
                        variant: ButtonVariant::Secondary,
                        on_press: move |_| last.set("Cancel".to_string()),
                    },
                    Button {
                        label: "Delete",
                        variant: ButtonVariant::Destructive,
                        on_press: move |_| last.set("Delete".to_string()),
                    },
                    Button {
                        label: "Outline",
                        variant: ButtonVariant::Outline,
                        on_press: move |_| last.set("Outline".to_string()),
                    },
                    Button {
                        label: "Ghost",
                        variant: ButtonVariant::Ghost,
                        on_press: move |_| last.set("Ghost".to_string()),
                    },
                },
            },
            Group {
                title: "Disabled",
                box {
                    style: row(),
                    Button { label: "Save", disabled: true },
                    Button {
                        label: "Cancel",
                        variant: ButtonVariant::Secondary,
                        disabled: true,
                    },
                },
            },
            Group {
                title: "Badges",
                box {
                    style: row(),
                    Badge { text: "new" },
                    Badge { text: "passing", tone: Tone::Success },
                    Badge { text: "3 warnings", tone: Tone::Warning },
                    Badge { text: "failed", tone: Tone::Destructive },
                },
            },
            Label { text: format!("Last pressed: {}", last.get()), tone: LabelTone::Muted },
        }
    }
}

/// The values the inputs are bound to, kept outside the section so switching away keeps them.
#[derive(Clone, Copy)]
struct Fields {
    name: Signal<String>,
    password: Signal<String>,
    subscribe: Signal<bool>,
    alerts: Signal<bool>,
    plan: Signal<usize>,
    size: Signal<Option<usize>>,
    language: Signal<Option<usize>>,
    volume: Signal<f64>,
    period: Signal<usize>,
    seats: Signal<f64>,
    due: Signal<Option<Date>>,
}

fn mode_name(mode: VimMode) -> &'static str {
    match mode {
        VimMode::Normal => "-- NORMAL --",
        VimMode::Insert => "-- INSERT --",
        VimMode::Visual => "-- VISUAL --",
        VimMode::VisualLine => "-- VISUAL LINE --",
        _ => "",
    }
}

/// Today in UTC, which is as close as the standard library gets without a time zone database.
fn today() -> Date {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 86_400);
    Date::default().add_days(days as i64)
}

fn inputs(fields: Fields) -> View {
    let Fields {
        name,
        password,
        subscribe,
        alerts,
        plan,
        size,
        language,
        volume,
        period,
        seats,
        due,
    } = fields;
    let notes_mode = state(VimMode::Normal);
    let summary = move || {
        let name = match name.get() {
            name if name.is_empty() => "No name".to_string(),
            name => name,
        };
        let language = language
            .get()
            .map_or_else(|| "no language".to_string(), |i| languages()[i].clone());
        vec![
            Fact::new(name).tone(LabelTone::Default),
            Fact::new(format!(
                "{}-character password",
                password.get().chars().count()
            )),
            Fact::new(if subscribe.get() {
                "subscribed"
            } else {
                "not subscribed"
            }),
            Fact::new(format!(
                "alerts {}",
                if alerts.get() { "on" } else { "off" }
            )),
            Fact::new(format!("{} plan", plans()[plan.get()])),
            Fact::new(
                size.get()
                    .and_then(|i| sizes().get(i).cloned())
                    .unwrap_or_else(|| "no size".to_string()),
            ),
            Fact::new(language),
            Fact::new(format!("volume {}", volume.get())),
            Fact::new(periods()[period.get()].to_lowercase()),
            Fact::new(format!("{} seats", seats.get())),
        ]
    };
    view! {
        box {
            style: section(),
            box {
                style: groups(),
                box {
                    style: form(28),
                    TextInput {
                        value: name,
                        label: "Name",
                        placeholder: "Ada Lovelace",
                        description: "Shown on your profile",
                    },
                    TextInput {
                        value: password,
                        label: "Password",
                        placeholder: "At least 8 characters",
                        mask: Some('•'),
                        error: password_error(&password.get()),
                    },
                    TextInput {
                        value: state(String::new()),
                        label: "Team",
                        placeholder: "Set by your admin",
                        disabled: true,
                    },
                },
                Group {
                    title: "Toggles",
                    Checkbox { checked: subscribe, label: "Subscribe" },
                    Switch { checked: alerts, label: "Alerts" },
                },
                Group {
                    title: "Radio group",
                    RadioGroup { options: plans(), selected: plan },
                },
                box {
                    style: form(20),
                    Select {
                        options: sizes(),
                        selected: size,
                        label: "Size",
                        placeholder: "Pick a size",
                    },
                    Combobox {
                        options: languages(),
                        selected: language,
                        label: "Language",
                        placeholder: "Pick a language",
                    },
                    TextArea {
                        value: state(String::new()),
                        label: "Notes",
                        placeholder: "Anything else",
                        vim: true,
                        vim_mode: notes_mode,
                        footer: view! {
                            Label { text: mode_name(notes_mode.get()).to_string(), tone: LabelTone::Muted }
                        },
                    },
                },
                SlashField {},
            },
            box {
                style: groups(),
                Group {
                    title: "Slider",
                    Slider { value: volume, step: 5.0, style: sized(28) },
                },
                Group {
                    title: "Segmented control",
                    SegmentedControl { options: periods(), selected: period },
                },
                box {
                    style: form(16),
                    NumberInput {
                        value: seats,
                        min: 1.0,
                        max: 99.0,
                        label: "Seats",
                        description: "↑/↓ to step",
                    },
                },
                box {
                    style: form(16),
                    DatePicker {
                        value: due,
                        today: Some(today()),
                        label: "Due",
                        placeholder: "Pick a day",
                    },
                },
            },
            FactLine { facts: summary(), style: wrapped() },
        }
    }
}

fn faq() -> Vec<String> {
    [
        "What is a drawer?",
        "Why one open at a time?",
        "What does a closed section keep?",
    ]
    .map(String::from)
    .to_vec()
}

fn faq_answer(index: usize) -> View {
    let answer = match index {
        0 => "A modal against an edge of the screen.",
        1 => "It is single: opening a section closes the others.",
        _ => "Nothing: its content mounts again when it opens.",
    };
    view! { Label { text: answer.to_string(), tone: LabelTone::Muted } }
}

/// A row of key hints at the left and an action at the right, closing a modal or drawer.
fn hint_footer() -> Style {
    style! { justify_content: space_between, align_items: center, margin: 1 0 0 0 }
}

fn containers(ratio: Signal<f64>, modal: Signal<bool>, palette: Signal<bool>) -> View {
    let confirming = state(false);
    let drawer = state(false);
    let asked = state(HashSet::from([0_usize]));
    let answer = state("nothing yet");
    view! {
        box {
            style: section(),
            Split {
                ratio: ratio,
                style: fill(),
                first: view! {
                    Panel {
                        title: "Files",
                        style: grow(),
                        Scrollable {
                            style: grow(),
                            each _, n in 0..40 {
                                text(format!("src/file_{n:02}.rs"))
                            },
                        },
                    }
                },
                second: view! {
                    Panel {
                        title: "Details",
                        style: grow(),
                        box {
                            style: spaced(),
                            box {
                                style: stack(),
                                Label { text: format!("Divider at {:.0}%", ratio.get() * 100.0) },
                                Label {
                                    text: "Drag it, or focus it and press ←/→.",
                                    tone: LabelTone::Muted,
                                },
                                Label { text: format!("Confirm dialog answered {}", answer.get()) },
                            },
                            box {
                                style: row(),
                                Button {
                                    label: "Modal",
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| modal.set(true),
                                },
                                Button {
                                    label: "Confirm",
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| confirming.set(true),
                                },
                                Button {
                                    label: "Palette",
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| palette.set(true),
                                },
                                Button {
                                    label: "Drawer",
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| drawer.set(true),
                                },
                            },
                            Accordion {
                                sections: faq(),
                                open: asked,
                                content: move |i: usize| faq_answer(i),
                                single: true,
                            },
                        },
                    }
                },
            },
            Modal {
                open: modal,
                title: "A modal",
                style: sized(56),
                Label { text: "It dims the screen behind it and traps focus." },
                Label {
                    text: "A click outside closes it too.",
                    tone: LabelTone::Muted,
                },
                box {
                    style: hint_footer(),
                    box {
                        style: row(),
                        KeyHint { key: "esc", label: "close" },
                        KeyHint { key: "tab", label: "focus" },
                    },
                    Button { label: "Close", on_press: move |_| modal.set(false) },
                },
            },
            Drawer {
                open: drawer,
                edge: DrawerEdge::Right,
                size: 44,
                title: "A drawer",
                box {
                    style: stack(),
                    Label { text: "It traps focus, like a modal." },
                    Label {
                        text: "A click outside closes it too.",
                        tone: LabelTone::Muted,
                    },
                    box {
                        style: hint_footer(),
                        KeyHint { key: "esc", label: "close" },
                        Button { label: "Close", on_press: move |_| drawer.set(false) },
                    },
                },
            },
            ConfirmDialog {
                open: confirming,
                title: "Delete the files?",
                message: "Nothing is deleted; the answer shows in the details panel.",
                confirm_label: "Delete",
                destructive: true,
                on_result: move |confirmed| answer.set(if confirmed { "delete" } else { "cancel" }),
            },
        }
    }
}

/// Shows a toast in `tone` from a button.
fn toast_button(label: &'static str, tone: Tone) -> View {
    let toaster = use_toaster();
    let title = format!("{label} toast");
    view! {
        Button {
            label: label.to_string(),
            variant: ButtonVariant::Secondary,
            on_press: move |_| {
                if let Some(toaster) = toaster {
                    toaster.show(
                        Toast::new(title.clone())
                            .description("Click it, or wait four seconds")
                            .tone(tone),
                    );
                }
            },
        }
    }
}

/// A progress bar in `tone`, captioned with the tone's name.
fn progress_row(name: &'static str, tone: Tone, progress: Signal<f64>) -> View {
    view! {
        box {
            style: row(),
            Label { text: name.to_string(), tone: LabelTone::Muted, style: sized(12) },
            ProgressBar { value: progress.get() / 100.0, tone: tone, style: sized(40) },
        }
    }
}

/// A made-up request log line, the `n`th since the showcase started.
fn log_line(n: usize) -> String {
    const ROUTES: [&str; 5] = [
        "/tasks",
        "/tasks/42",
        "/projects",
        "/search?q=log",
        "/health",
    ];
    const METHODS: [&str; 3] = ["GET", "GET", "POST"];
    let status = if n % 11 == 7 { 500 } else { 200 };
    format!(
        "{:02}:{:02} {:<4} {:<14} {status} {}ms",
        n / 60 % 60,
        n % 60,
        METHODS[n % METHODS.len()],
        ROUTES[n * 7 % ROUTES.len()],
        n * 37 % 90 + 3,
    )
}

fn log_style() -> Style {
    style! { width: 38, height: 6 }
}

#[component]
fn Feedback(progress: Signal<f64>, log: Signal<Vec<String>>) -> View {
    view! {
        box {
            style: section(),
            box {
                style: groups(),
                Group {
                    title: "Progress",
                    box {
                        style: spaced(),
                        box {
                            style: row(),
                            Label {
                                text: format!("{}%", progress.get()),
                                tone: LabelTone::Muted,
                                style: sized(12),
                            },
                            Slider { value: progress, step: 5.0, style: sized(40) },
                        },
                        { progress_row("Default", Tone::Default, progress) },
                        { progress_row("Success", Tone::Success, progress) },
                        { progress_row("Warning", Tone::Warning, progress) },
                        { progress_row("Destructive", Tone::Destructive, progress) },
                    },
                },
                box {
                    style: spaced(),
                    Group {
                        title: "Spinner",
                        Spinner { label: "Working" },
                    },
                    Group {
                        title: "Log",
                        LogView {
                            count: log.with(Vec::len),
                            line: move |i: usize| log.with(|log: &Vec<String>| log[i].clone()),
                            style: log_style(),
                        },
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Toasts",
                    box {
                        style: row(),
                        { toast_button("Default", Tone::Default) },
                        { toast_button("Success", Tone::Success) },
                        { toast_button("Warning", Tone::Warning) },
                        { toast_button("Destructive", Tone::Destructive) },
                    },
                },
                Group {
                    title: "Tooltip",
                    Tooltip {
                        text: "Shown while focused or hovered",
                        side: TooltipSide::Below,
                        Button { label: "Hover me", variant: ButtonVariant::Ghost },
                    },
                },
            },
        }
    }
}

fn file_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("New").hint("n"),
        MenuItem::new("Open").hint("o"),
        MenuItem::new("Save").hint("s"),
        MenuItem::new("Save as"),
        MenuItem::new("Close").separated(),
    ]
}

fn edit_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Undo").hint("u"),
        MenuItem::new("Redo").hint("r").disabled(),
        MenuItem::new("Cut").hint("x").separated(),
        MenuItem::new("Copy").hint("c"),
        MenuItem::new("Paste").hint("v"),
    ]
}

fn context_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Cut"),
        MenuItem::new("Copy").hint("c"),
        MenuItem::new("Paste").separated(),
    ]
}

fn picker_style() -> Style {
    style! { width: 50, height: 12 }
}

fn panes() -> Vec<String> {
    ["Overview", "Activity", "Settings"]
        .map(String::from)
        .to_vec()
}

fn pane(text: &'static str) -> View {
    view! { Label { text: text.to_string(), tone: LabelTone::Muted } }
}

fn navigation(chosen: Signal<String>) -> View {
    let picking = state(false);
    let page = state(4_usize);
    let tab = state(0_usize);
    let here = state(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let menus = || {
        vec![
            MenuBarMenu::new("File", file_items()),
            MenuBarMenu::new("Edit", edit_items()),
        ]
    };
    view! {
        box {
            style: section(),
            Group {
                title: "Menu bar",
                MenuBar {
                    menus: menus(),
                    on_select: move |(menu, item): (usize, usize)| {
                        let menu = &menus()[menu];
                        chosen.set(format!("{} › {}", menu.label, menu.items[item].label));
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Menu",
                    box {
                        Menu {
                            label: "Actions",
                            items: file_items(),
                            variant: ButtonVariant::Secondary,
                            on_select: move |i: usize| chosen.set(format!("Actions › {}", file_items()[i].label)),
                        },
                    },
                },
                Group {
                    title: "Tabs",
                    Tabs {
                        tabs: panes(),
                        selected: tab,
                        style: style! { width: 40, gap: 1 0 },
                        match tab.get() {
                            0 => { { pane("What the project is, at a glance.") } },
                            1 => { { pane("What changed, newest first.") } },
                            _ => { { pane("How the project is set up.") } },
                        }
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Context menu",
                    ContextMenu {
                        items: context_items(),
                        on_select: move |i: usize| chosen.set(format!("Context › {}", context_items()[i].label)),
                        Label {
                            text: "Right-press anywhere in this text, or select some first.",
                            tone: LabelTone::Muted,
                        },
                    },
                },
                Group {
                    title: "File picker",
                    box {
                        Button {
                            label: "Pick a file…",
                            variant: ButtonVariant::Secondary,
                            on_press: move |_| picking.set(true),
                        },
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Breadcrumbs",
                    Breadcrumbs {
                        items: trail(),
                        on_select: move |i: usize| chosen.set(format!("Breadcrumbs › {}", trail()[i])),
                    },
                },
                Group {
                    title: "Pagination",
                    box {
                        style: row(),
                        Pagination { pages: 20, page: page },
                        Label { text: format!("page {} of 20", page.get() + 1), tone: LabelTone::Muted },
                    },
                },
            },
            Label { text: format!("Last chosen: {}", chosen.get()), tone: LabelTone::Muted },
            Modal {
                open: picking,
                title: "Pick a file",
                FilePicker {
                    root: here.get(),
                    on_pick: move |path: PathBuf| {
                        chosen.set(format!("File › {}", path.display()));
                        picking.set(false);
                    },
                    style: picker_style(),
                },
            },
        }
    }
}

fn project() -> Vec<TreeNode> {
    let file = |dir: &str, name: &str| TreeNode::new(format!("{dir}/{name}"), name);
    vec![
        TreeNode::new("src", "src").with_children(vec![
            file("src", "lib.rs"),
            TreeNode::new("src/view", "view").with_children(vec![
                file("src/view", "mod.rs"),
                file("src/view", "tests.rs"),
            ]),
            TreeNode::new("src/runtime", "runtime").with_children(
                (0..30)
                    .map(|n| file("src/runtime", &format!("part_{n:02}.rs")))
                    .collect(),
            ),
        ]),
        TreeNode::new("docs", "docs")
            .with_children(vec![file("docs", "README.md"), file("docs", "GLOSSARY.md")]),
        TreeNode::new("Cargo.toml", "Cargo.toml"),
    ]
}

/// How many CPU samples the table shows after each process's own columns.
const SAMPLES: usize = 200;

fn processes() -> Vec<Column> {
    let mut columns = vec![
        Column::new("PID", 6),
        Column::new("Name", 14),
        Column::new("CPU", 5),
        Column::new("Memory", 8),
    ];
    columns.extend((1..=SAMPLES).map(|n| Column::new(format!("s{n}"), 4)));
    columns
}

/// The selections the data views write, kept outside the section so switching away keeps them.
#[derive(Clone, Copy)]
struct Data {
    item: Signal<usize>,
    marked: Signal<HashSet<usize>>,
    expanded: Signal<HashSet<String>>,
    node: Signal<Option<String>>,
    process: Signal<usize>,
    activated: Signal<String>,
}

/// A data view's column: as wide as given and as tall as the row, so the view inside can fill it.
fn data_column(width: u16) -> Style {
    style! { ..column(width), min_height: 0 }
}

fn data(data: Data) -> View {
    let Data {
        item,
        marked,
        expanded,
        node,
        process,
        activated,
    } = data;
    view! {
        box {
            style: section(),
            box {
                style: style! { ..fill(), gap: 0 4 },
                Group {
                    title: "List · 100 000 rows",
                    style: data_column(22),
                    List {
                        count: 100_000,
                        selected: item,
                        marked: Some(marked),
                        render: move |i| text(format!("Item {i}")).into(),
                        on_activate: move |i: usize| activated.set(format!("item {i}")),
                        style: fill(),
                    },
                },
                Group {
                    title: "Tree",
                    style: data_column(24),
                    Tree {
                        nodes: project(),
                        expanded: expanded,
                        selected: node,
                        on_activate: move |id: String| activated.set(id),
                        style: fill(),
                    },
                },
                Group {
                    title: format!("Table · 10 000 rows × {} columns", 4 + SAMPLES),
                    style: data_column(44),
                    Table {
                        columns: processes(),
                        count: 10_000,
                        cell: move |(row, column): (usize, usize)| match column {
                            0 => format!("{}", 1000 + row),
                            1 => format!("worker-{row}"),
                            2 => format!("{}.{}%", row % 100, row % 10),
                            3 => format!("{} MB", 16 + row % 512),
                            _ => format!("{}%", (row * 7 + column * 13) % 100),
                        },
                        selected: process,
                        on_activate: move |i: usize| activated.set(format!("process {}", 1000 + i)),
                        style: fill(),
                    },
                },
            },
            FactLine {
                facts: vec![
                    Fact::new("enter activates a row"),
                    Fact::new(format!("last activated: {}", activated.get())),
                    Fact::new(format!("{} list rows marked", marked.with(HashSet::len))),
                ],
            },
        }
    }
}

const SNIPPET: &str = r#"use tuidom_ui::{App, component, state, view};

// A counter: each click adds one.
#[component]
fn Counter(start: i32) -> View {
    let count = state(start.get());
    view! {
        box {
            on_click: move || count.update(|n| *n += 1),
            text(format!("clicked {} times", count.get())),
        }
    }
}"#;

const NOTES: &str = "# Release notes

Text nodes can now hold **spans**, each in a style of its own, so *rich text* wraps like any \
other text.

- `CodeView` numbers lines a highlighter colors
- `MarkdownView` lays out documents like this one
- [x] both follow the theme

> Spans use palette colors, so press `t` and watch them change.

~~Muted~~ struck text, and a [link](https://example.com) to click.
";

const KEYWORDS: [&str; 9] = [
    "use", "fn", "let", "move", "pub", "mut", "match", "if", "else",
];

/// A toy highlighter for the snippet: keywords, strings, comments, and macro calls.
fn highlight(line: &str) -> Vec<Span> {
    let keyword = SpanStyle::default().color(Color::var("--primary")).bold();
    let string = SpanStyle::default().color(Color::var("--success"));
    let comment = SpanStyle::default()
        .color(Color::var("--muted-foreground"))
        .italic();
    let call = SpanStyle::default().color(Color::var("--warning"));
    if let Some(at) = line.find("//") {
        let mut spans = highlight(&line[..at]);
        spans.push(Span::new(&line[at..], comment));
        return spans;
    }
    let mut spans = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').map_or(rest.len(), |end| end + 2);
            spans.push(Span::new(&rest[..end], string.clone()));
            rest = &rest[end..];
            continue;
        }
        let word = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if word == 0 {
            let len = rest.chars().next().map_or(1, char::len_utf8);
            spans.push(Span::plain(&rest[..len]));
            rest = &rest[len..];
            continue;
        }
        let (ident, after) = rest.split_at(word);
        let style = if KEYWORDS.contains(&ident) {
            keyword.clone()
        } else if after.starts_with('!') {
            call.clone()
        } else {
            SpanStyle::default()
        };
        spans.push(Span::new(ident, style));
        rest = after;
    }
    spans
}

fn viewer(width: u16) -> Style {
    style! { ..column(width), min_height: 0 }
}

fn tones() -> Vec<(&'static str, LabelTone)> {
    vec![
        ("Default", LabelTone::Default),
        ("Muted", LabelTone::Muted),
        ("Faint", LabelTone::Faint),
        ("Accent", LabelTone::Accent),
        ("Success", LabelTone::Success),
        ("Warning", LabelTone::Warning),
        ("Destructive", LabelTone::Destructive),
    ]
}

fn text_section() -> View {
    let toaster = use_toaster();
    let snippet: Vec<String> = SNIPPET.lines().map(String::from).collect();
    let count = snippet.len();
    let snippet = state(snippet);
    view! {
        box {
            style: section(),
            box {
                style: groups(),
                Group {
                    title: "Label tones",
                    box {
                        style: row(),
                        each _, (name, tone) in tones() {
                            Label { text: name.to_string(), tone: tone }
                        },
                    },
                },
                Group {
                    title: "Emphasis",
                    box {
                        style: row(),
                        Label { text: "Bold", style: styled(|s| s.bold(true)) },
                        Label { text: "Italic", style: styled(|s| s.italic(true)) },
                        Label { text: "Underlined", style: styled(|s| s.underline(true)) },
                        Label { text: "Struck", style: styled(|s| s.strikethrough(true)) },
                        Label { text: "Dim", style: styled(|s| s.dim(true)) },
                    },
                },
            },
            box {
                style: style! { ..fill(), gap: 0 4 },
                Group {
                    title: "Code view",
                    style: viewer(46),
                    CodeView {
                        count: count,
                        line: move |i: usize| snippet.with(|lines: &Vec<String>| highlight(&lines[i])),
                        style: fill(),
                    },
                },
                Group {
                    title: "Markdown view",
                    style: viewer(44),
                    MarkdownView {
                        source: NOTES.to_string(),
                        on_link: move |url: String| {
                            if let Some(toaster) = toaster {
                                toaster.show(Toast::new("Link clicked").description(url));
                            }
                        },
                        style: fill(),
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Dividers",
                    box {
                        style: column(30),
                        Label { text: "Above", tone: LabelTone::Muted },
                        Divider {},
                        box {
                            style: row(),
                            Label { text: "Left", tone: LabelTone::Muted },
                            Divider { orientation: DividerOrientation::Vertical },
                            Label { text: "Right", tone: LabelTone::Muted },
                        },
                    },
                },
                Group {
                    title: "Fact line",
                    FactLine {
                        facts: vec![
                            Fact::new("Build").tone(LabelTone::Accent),
                            Fact::new("Echo").tone(LabelTone::Default),
                            Fact::new("2.3s"),
                            Fact::new("80.1 tok/s"),
                        ],
                    },
                },
                Group {
                    title: "Status bar",
                    StatusBar {
                        style: style! { width: 44, padding: 0 },
                        left: view! { Label { text: "~/inbox", tone: LabelTone::Muted } },
                        right: fragment([
                            view! { Label { text: "3 unread", tone: LabelTone::Muted } },
                            view! { KeyHint { key: "enter", label: "open" } },
                            view! { KeyHint { key: "/", label: "search" } },
                        ]),
                    },
                },
            },
        }
    }
}

fn showcase() -> View {
    let theme = install_theme(Theme::dark());
    let dark = state(true);
    let tab = state(0_usize);
    let messages = state(opening());
    let draft = state(String::new());
    let last = state(String::from("nothing yet"));
    let fields = Fields {
        name: state(String::new()),
        password: state(String::new()),
        subscribe: state(true),
        alerts: state(false),
        plan: state(0),
        size: state(None),
        language: state(None),
        volume: state(40.0),
        period: state(1),
        seats: state(5.0),
        due: state(None),
    };
    let ratio = state(0.4);
    let progress = state(60.0);
    let log = state((0..20).map(log_line).collect::<Vec<_>>());
    spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_millis(700));
        ticks.tick().await;
        loop {
            ticks.tick().await;
            log.update(|log| log.push(log_line(log.len())));
        }
    });
    let modal = state(false);
    let palette = state(false);
    let chosen = state(String::from("nothing yet"));
    let data_state = Data {
        item: state(0),
        marked: state(HashSet::new()),
        expanded: state(HashSet::from(["src".to_string()])),
        node: state(Some("src".to_string())),
        process: state(0),
        activated: state(String::from("nothing yet")),
    };

    let help = state(false);
    let doc = use_document().expect("an App body has a document");
    let quit = doc.clone();
    let switch_theme = move || {
        let next = !dark.get();
        dark.set(next);
        theme.set(if next { Theme::dark() } else { Theme::light() });
    };
    doc.on_key_press(doc.root(), move |key| {
        if key.code == KeyCode::Char('p') && key.modifiers == KeyModifiers::CONTROL {
            palette.set(true);
            return;
        }
        if key.edits_input() {
            return;
        }
        match key.code {
            KeyCode::Char('t') => switch_theme(),
            KeyCode::Char('?') => help.set(true),
            KeyCode::Char('q') => quit.quit(),
            _ => {}
        }
    })
    .expect("registering the key handler");
    let quitting = state(false);
    effect(move || {
        if quitting.get() {
            doc.quit();
        }
    });
    let run_command = move |index: usize| {
        let sections = sections().len();
        match index.checked_sub(sections) {
            None => tab.set(index),
            Some(0) => switch_theme(),
            Some(1) => {
                tab.set(section_index("Containers"));
                modal.set(true);
            }
            Some(2) => help.set(true),
            Some(_) => quitting.set(true),
        }
    };

    view! {
        Toaster {
            box {
                style: screen(),
                box {
                    style: sidebar(),
                    box {
                        style: stack(),
                        Label { text: "tuidom-components", style: heading() },
                        Label {
                            text: "every component, under one theme",
                            tone: LabelTone::Muted,
                            style: wrapped(),
                        },
                    },
                    List {
                        count: sections().len(),
                        selected: tab,
                        render: move |i: usize| text(sections()[i].clone()).into(),
                        style: fill(),
                    },
                },
                box {
                    style: main_column(),
                    match tab.get() {
                        0 => { { prompt(messages, draft) } },
                        1 => { { buttons(last) } },
                        2 => { { inputs(fields) } },
                        3 => { { containers(ratio, modal, palette) } },
                        4 => Feedback { progress: progress, log: log },
                        5 => { { navigation(chosen) } },
                        6 => { { data(data_state) } },
                        _ => { { text_section() } },
                    },
                    StatusBar {
                        style: style! { padding: 0 },
                        left: view! {
                            Label {
                                text: if dark.get() { "dark theme" } else { "light theme" }.to_string(),
                                tone: LabelTone::Muted,
                            }
                        },
                        right: fragment([
                            view! { KeyHint { key: "tab", label: "focus" } },
                            view! { KeyHint { key: "ctrl+p", label: "commands" } },
                            view! { KeyHint { key: "?", label: "keys" } },
                            view! { KeyHint { key: "q", label: "quit" } },
                        ]),
                    },
                },
                KeyHelp { open: help, groups: key_groups() },
                CommandPalette {
                    open: palette,
                    commands: palette_commands(),
                    placeholder: "Search commands",
                    on_select: Callback::new(run_command),
                },
            }
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(showcase).copy_on_select(true).run().await
}

#[cfg(test)]
mod tests {
    use tuidom::headless::ScreenColor;
    use tuidom_ui::testing::Harness;

    use super::*;

    #[test]
    fn the_prompt_sends_on_enter_and_breaks_a_line_on_alt_enter() {
        let mut h = Harness::new(120, 36, showcase);
        h.click_text("Ask anything…");
        h.type_text("first");
        h.press_with(KeyCode::Enter, KeyModifiers::ALT);
        h.type_text("second");
        assert!(h.find_text("You said").is_none());
        let (_, footer) = h.find_text("Build · Echo · tuidom").unwrap();
        assert_eq!(h.find_text("first").map(|(_, y)| y), Some(footer - 3));

        h.press(KeyCode::Enter);
        assert!(h.find_text("You said: first").is_some());
        assert!(h.find_text("4 messages").is_some());
        assert_eq!(
            h.find_text("Ask anything…").map(|(_, y)| y),
            Some(footer - 2),
            "the emptied prompt is one row again"
        );
    }

    #[test]
    fn the_sidebar_and_the_palette_switch_sections() {
        let mut h = Harness::new(120, 36, showcase);
        h.click_text("Buttons");
        assert!(h.find_text("Variants").is_some());

        h.press_with(KeyCode::Char('p'), KeyModifiers::CONTROL);
        h.type_text("go to data");
        h.press(KeyCode::Enter);
        assert!(h.find_text("List · 100 000 rows").is_some());
    }

    /// What `variable` renders as under the default theme, as a background.
    fn swatch(variable: &'static str) -> Option<ScreenColor> {
        let mut h = Harness::new(1, 1, move || {
            install_theme(Theme::default());
            let mut fill = Style::new();
            fill.background(Color::var(variable));
            view! { box { style: fill.clone(), text(" ") } }
        });
        h.cell(0, 0).and_then(|c| c.bg)
    }

    #[test]
    fn the_sidebar_and_the_user_message_sit_on_the_surface_with_the_bar_on_the_message() {
        let mut h = Harness::new(120, 36, showcase);
        let card = swatch("--card");
        let primary = swatch("--primary");
        let (x, y) = h.find_text("tuidom-components").unwrap();
        assert_eq!(h.cell(x, y).and_then(|c| c.bg), card);

        let (x, y) = h.find_text("What does this section show?").unwrap();
        assert_eq!(h.cell(x, y).and_then(|c| c.bg), card);
        let bar = h.cell(x - 3, y).unwrap();
        assert_eq!((bar.text.as_str(), bar.fg), ("┃", primary));
        assert_ne!(bar.bg, card);
    }
}
