//! Every component in `tuidom-components`, a section per tab, under a switchable theme.
//!
//! Tab / Shift-Tab   — move focus (hovering focuses too)
//! Left / Right      — switch sections while the tab strip is focused
//! Enter / Space     — press a button, toggle a checkbox or switch, open or pick in a select, combobox or menu
//! Enter             — break a line in the notes, where Up and Down stay inside and Tab leaves
//! Typing            — filter a combobox's options or the command palette's commands
//! Arrows            — move a radio selection, a slider, a list's highlight, or a split
//! PageUp / PageDown, Home / End — move through a list, tree, or table, or scroll the log
//! End               — follow the log's newest line again, as does clicking its count
//! Space, Shift+arrows — mark rows of the list; Ctrl-A marks them all and Escape clears them
//! Left / Right      — collapse or expand a tree node while the tree is focused
//! Left / Right      — scroll the table a column at a time while it is focused
//! Mouse drag        — move the split's divider
//! Right press       — open the context menu in Navigation
//! . / Backspace     — show hidden files, or move up a folder, in the file picker
//! Ctrl-P            — open the command palette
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
use tuidom::style::{AlignItems, Color, EdgeInsets, FlexDirection, FlexGap, Length, Style};
use tuidom_components::{
    Accordion, AccordionProps, Badge, BadgeProps, Breadcrumbs, BreadcrumbsProps, Button,
    ButtonProps, ButtonVariant, Checkbox, CheckboxProps, CodeView, CodeViewProps, Column, Combobox,
    ComboboxProps, CommandPalette, CommandPaletteProps, ConfirmDialog, ConfirmDialogProps,
    ContextMenu, ContextMenuProps, Date, DatePicker, DatePickerProps, Divider, DividerProps,
    Drawer, DrawerProps, Edge, FilePicker, FilePickerProps, KeyHelp, KeyHelpProps, KeyHint,
    KeyHintProps, Label, LabelProps, LabelTone, List, ListProps, LogView, LogViewProps,
    MarkdownView, MarkdownViewProps, Menu, MenuBar, MenuBarMenu, MenuBarProps, MenuItem, MenuProps,
    Modal, ModalProps, NumberInput, NumberInputProps, Orientation, Pagination, PaginationProps,
    Panel, PanelProps, ProgressBar, ProgressBarProps, RadioGroup, RadioGroupProps, Scrollable,
    ScrollableProps, SegmentedControl, SegmentedControlProps, Select, SelectProps, Side, Slider,
    SliderProps, Spinner, SpinnerProps, Split, SplitProps, StatusBar, StatusBarProps, Suggestions,
    SuggestionsProps, Switch, SwitchProps, Table, TableProps, Tabs, TabsProps, TextArea,
    TextAreaProps, TextInput, TextInputProps, Theme, Toast, Toaster, ToasterProps, Tone, Tooltip,
    TooltipProps, Tree, TreeNode, TreeProps, install_theme, use_toaster,
};

use tuidom_ui::{
    App, Callback, Children, Signal, View, component, derived, effect, fragment, node_ref, spawn,
    state, text, use_document, view,
};

fn screen() -> Style {
    let mut style = Style::new();
    style.width(Length::Percent(100.0));
    style.height(Length::Percent(100.0));
    style.flex_direction(FlexDirection::Column);
    style
}

fn page() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_grow(1.0);
    style.min_height(Length::Cells(0));
    style.padding(EdgeInsets::symmetric(2, 1));
    style.gap(FlexGap::new(1, 0));
    style
}

fn section() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.padding(EdgeInsets::new(1, 0, 0, 0));
    style.gap(FlexGap::new(1, 0));
    style.flex_grow(1.0);
    style.min_height(Length::Cells(0));
    style
}

fn row() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 2));
    style
}

fn groups() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 4));
    style.align_items(AlignItems::FlexStart);
    style
}

fn column(width: u16) -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.width(Length::Cells(width));
    style
}

fn form(width: u16) -> Style {
    let mut style = column(width);
    style.gap(FlexGap::new(1, 0));
    style
}

fn sized(width: u16) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(width));
    style
}

fn grow() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style
}

/// Grows into the height its column has left, and no further. A column item otherwise floors at
/// its content, and the data views below are as tall as every row they hold.
fn fill() -> Style {
    let mut style = grow();
    style.min_height(Length::Cells(0));
    style
}

fn heading() -> Style {
    let mut style = Style::new();
    style.bold(true);
    style
}

fn header() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 2));
    style
}

fn stack() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

fn spaced() -> Style {
    let mut style = stack();
    style.gap(FlexGap::new(1, 0));
    style
}

fn styled(apply: fn(&mut Style)) -> Style {
    let mut style = Style::new();
    apply(&mut style);
    style
}

fn sections() -> Vec<String> {
    [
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

/// "Go to" each section, then theme, modal and quit.
fn palette_commands() -> Vec<MenuItem> {
    let mut commands: Vec<MenuItem> = sections()
        .into_iter()
        .map(|section| MenuItem::new(format!("Go to {section}")))
        .collect();
    commands.push(MenuItem::new("Switch theme").hint("t").separated());
    commands.push(MenuItem::new("Open modal"));
    commands.push(MenuItem::new("Quit").hint("q").separated());
    commands
}

/// A field that suggests a command once it starts with `/`, keeping focus while it does.
#[component]
fn SlashField() -> View {
    let value = state(String::new());
    let field = node_ref();
    let query = derived(move || value.with(|v| v.strip_prefix('/').map(str::to_string)));
    view! {
        box {
            style: form(20),
            text("Command") { style: heading() },
            input {
                ref: field,
                bind_value: value,
                style: styled(|s| {
                    s.height(Length::Cells(1));
                    s.background(Color::var("--input"));
                }),
            },
            text("Type / for commands") { style: styled(|s| { s.color(Color::var("--muted-foreground")); }) },
            Suggestions {
                items: palette_commands(),
                query: query.get().unwrap_or_default(),
                open: query.get().is_some(),
                anchor: field,
                input: field,
                on_choose: move |i: usize| {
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

fn keys(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, what)| (key.to_string(), what.to_string()))
        .collect()
}

/// The keys listed by `?`, a shorter form of the module docs above.
fn key_groups() -> Vec<(String, Vec<(String, String)>)> {
    vec![
        (
            "Anywhere".to_string(),
            keys(&[
                ("tab", "move focus"),
                ("ctrl-p", "command palette"),
                ("t", "switch theme"),
                ("?", "this list"),
                ("q", "quit"),
            ]),
        ),
        (
            "Collections".to_string(),
            keys(&[
                ("↑/↓", "move"),
                ("pgup/pgdn", "a screenful"),
                ("home/end", "either end"),
                ("space", "mark a row"),
                ("ctrl-a", "mark all"),
            ]),
        ),
        (
            "Controls".to_string(),
            keys(&[
                ("enter/space", "press or toggle"),
                ("←/→", "tabs, segments, pages"),
                ("↑/↓", "step a number"),
                (".", "hidden files"),
                ("backspace", "folder up"),
            ]),
        ),
    ]
}

fn sizes() -> Vec<String> {
    ["Small", "Medium", "Large", "Extra large"]
        .map(String::from)
        .to_vec()
}

/// A bold caption over `children`, the way each section labels what it shows.
#[component]
fn Group(title: String, children: Children) -> View {
    view! {
        box {
            style: stack(),
            Label { text: title.get(), style: heading() },
            { children },
        }
    }
}

fn buttons(last: Signal<String>) -> View {
    view! {
        box {
            style: section(),
            Group {
                title: "Variants".to_string(),
                box {
                    style: row(),
                    Button { label: "Save".to_string(), on_press: move |_| last.set("Save".to_string()) },
                    Button {
                        label: "Cancel".to_string(),
                        variant: ButtonVariant::Secondary,
                        on_press: move |_| last.set("Cancel".to_string()),
                    },
                    Button {
                        label: "Delete".to_string(),
                        variant: ButtonVariant::Destructive,
                        on_press: move |_| last.set("Delete".to_string()),
                    },
                    Button {
                        label: "Outline".to_string(),
                        variant: ButtonVariant::Outline,
                        on_press: move |_| last.set("Outline".to_string()),
                    },
                    Button {
                        label: "Ghost".to_string(),
                        variant: ButtonVariant::Ghost,
                        on_press: move |_| last.set("Ghost".to_string()),
                    },
                },
            },
            Group {
                title: "Disabled".to_string(),
                box {
                    style: row(),
                    Button { label: "Save".to_string(), disabled: true },
                    Button {
                        label: "Cancel".to_string(),
                        variant: ButtonVariant::Secondary,
                        disabled: true,
                    },
                },
            },
            Group {
                title: "Badges".to_string(),
                box {
                    style: row(),
                    Badge { text: "new".to_string() },
                    Badge { text: "passing".to_string(), tone: Tone::Success },
                    Badge { text: "3 warnings".to_string(), tone: Tone::Warning },
                    Badge { text: "failed".to_string(), tone: Tone::Destructive },
                },
            },
            Label { text: format!("Last pressed: {}", last.get()), tone: LabelTone::Muted },
        }
    }
}

/// The values the inputs are bound to, kept outside the tab so switching away keeps them.
#[derive(Clone, Copy)]
struct Fields {
    name: Signal<String>,
    password: Signal<String>,
    subscribe: Signal<bool>,
    alerts: Signal<bool>,
    plan: Signal<usize>,
    size: Signal<usize>,
    language: Signal<Option<usize>>,
    volume: Signal<f64>,
    period: Signal<usize>,
    seats: Signal<f64>,
    due: Signal<Option<Date>>,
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
    let summary = move || {
        let name = match name.get() {
            name if name.is_empty() => "No name".to_string(),
            name => name,
        };
        let language = language
            .get()
            .map_or_else(|| "no language".to_string(), |i| languages()[i].clone());
        format!(
            "{name} · {}-character password · {} · alerts {} · {} plan · {} · {language} · volume {} · {} · {} seats",
            password.get().chars().count(),
            if subscribe.get() {
                "subscribed"
            } else {
                "not subscribed"
            },
            if alerts.get() { "on" } else { "off" },
            plans()[plan.get()],
            sizes()[size.get()],
            volume.get(),
            periods()[period.get()].to_lowercase(),
            seats.get(),
        )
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
                        label: "Name".to_string(),
                        placeholder: "Ada Lovelace".to_string(),
                        description: "Shown on your profile".to_string(),
                    },
                    TextInput {
                        value: password,
                        label: "Password".to_string(),
                        placeholder: "At least 8 characters".to_string(),
                        mask: Some('•'),
                        error: password_error(&password.get()),
                    },
                    TextInput {
                        value: state(String::new()),
                        label: "Team".to_string(),
                        placeholder: "Set by your admin".to_string(),
                        disabled: true,
                    },
                },
                Group {
                    title: "Toggles".to_string(),
                    Checkbox { checked: subscribe, label: "Subscribe".to_string() },
                    Switch { checked: alerts, label: "Alerts".to_string() },
                },
                Group {
                    title: "Radio group".to_string(),
                    RadioGroup { options: plans(), selected: plan },
                },
                box {
                    style: form(20),
                    Select { options: sizes(), selected: size, label: "Size".to_string() },
                    Combobox {
                        options: languages(),
                        selected: language,
                        label: "Language".to_string(),
                        placeholder: "Pick a language".to_string(),
                    },
                    TextArea {
                        value: state(String::new()),
                        label: "Notes".to_string(),
                        placeholder: "Anything else".to_string(),
                    },
                },
                SlashField {},
            },
            box {
                style: groups(),
                Group {
                    title: "Slider".to_string(),
                    Slider { value: volume, step: 5.0, style: sized(28) },
                },
                Group {
                    title: "Segmented control".to_string(),
                    SegmentedControl { options: periods(), selected: period },
                },
                box {
                    style: form(16),
                    NumberInput {
                        value: seats,
                        min: 1.0,
                        max: 99.0,
                        label: "Seats".to_string(),
                        description: "↑/↓ to step".to_string(),
                    },
                },
                box {
                    style: form(16),
                    DatePicker {
                        value: due,
                        today: Some(today()),
                        label: "Due".to_string(),
                        placeholder: "Pick a day".to_string(),
                    },
                },
            },
            Label { text: summary(), tone: LabelTone::Muted },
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

fn drawer_style() -> Style {
    let mut style = stack();
    style.gap(FlexGap::new(1, 0));
    style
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
                        title: "Files".to_string(),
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
                        title: "Details".to_string(),
                        style: grow(),
                        box {
                            style: spaced(),
                            box {
                                style: stack(),
                                Label { text: format!("Divider at {:.0}%", ratio.get() * 100.0) },
                                Label {
                                    text: "Drag it, or focus it and press ←/→.".to_string(),
                                    tone: LabelTone::Muted,
                                },
                                Label { text: format!("Confirm dialog answered {}", answer.get()) },
                            },
                            box {
                                style: row(),
                                Button {
                                    label: "Modal".to_string(),
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| modal.set(true),
                                },
                                Button {
                                    label: "Confirm dialog".to_string(),
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| confirming.set(true),
                                },
                                Button {
                                    label: "Palette".to_string(),
                                    variant: ButtonVariant::Secondary,
                                    on_press: move |_| palette.set(true),
                                },
                                Button {
                                    label: "Drawer".to_string(),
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
                title: "A modal".to_string(),
                box {
                    style: spaced(),
                    Label { text: "Escape or a click outside closes it.".to_string() },
                    box {
                        Button { label: "Close".to_string(), on_press: move |_| modal.set(false) },
                    },
                },
            },
            Drawer {
                open: drawer,
                edge: Edge::Right,
                size: 44,
                title: "A drawer".to_string(),
                box {
                    style: drawer_style(),
                    Label { text: "Escape or a click outside closes it.".to_string() },
                    Label {
                        text: "It traps focus, like a modal.".to_string(),
                        tone: LabelTone::Muted,
                    },
                    box {
                        Button { label: "Close".to_string(), on_press: move |_| drawer.set(false) },
                    },
                },
            },
            ConfirmDialog {
                open: confirming,
                title: "Delete the files?".to_string(),
                message: "Nothing is deleted; the answer shows in the details panel.".to_string(),
                confirm_label: "Delete".to_string(),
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
                    toaster.show(Toast {
                        title: title.clone(),
                        description: "Click it, or wait four seconds".to_string(),
                        tone,
                    });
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
    let mut style = sized(38);
    style.height(Length::Cells(6));
    style
}

#[component]
fn Feedback(progress: Signal<f64>, log: Signal<Vec<String>>) -> View {
    view! {
        box {
            style: section(),
            box {
                style: groups(),
                Group {
                    title: "Progress".to_string(),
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
                        title: "Spinner".to_string(),
                        Spinner { label: "Working".to_string() },
                    },
                    Group {
                        title: "Log".to_string(),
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
                    title: "Toasts".to_string(),
                    box {
                        style: row(),
                        { toast_button("Default", Tone::Default) },
                        { toast_button("Success", Tone::Success) },
                        { toast_button("Warning", Tone::Warning) },
                        { toast_button("Destructive", Tone::Destructive) },
                    },
                },
                Group {
                    title: "Tooltip".to_string(),
                    Tooltip {
                        text: "Shown while focused or hovered".to_string(),
                        side: Side::Below,
                        Button { label: "Hover me".to_string(), variant: ButtonVariant::Ghost },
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
    let mut style = sized(50);
    style.height(Length::Cells(12));
    style
}

fn navigation(chosen: Signal<String>) -> View {
    let picking = state(false);
    let page = state(4_usize);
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
                title: "Menu bar".to_string(),
                MenuBar {
                    menus: menus(),
                    on_select: move |(menu, item): (usize, usize)| {
                        let menu = &menus()[menu];
                        chosen.set(format!("{} › {}", menu.label, menu.items[item].label));
                    },
                },
            },
            Group {
                title: "Menu".to_string(),
                box {
                    Menu {
                        label: "Actions".to_string(),
                        items: file_items(),
                        variant: ButtonVariant::Secondary,
                        on_select: move |i: usize| chosen.set(format!("Actions › {}", file_items()[i].label)),
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Context menu".to_string(),
                    ContextMenu {
                        items: context_items(),
                        on_select: move |i: usize| chosen.set(format!("Context › {}", context_items()[i].label)),
                        Label {
                            text: "Right-press anywhere in this text, or select some first.".to_string(),
                            tone: LabelTone::Muted,
                        },
                    },
                },
                Group {
                    title: "File picker".to_string(),
                    box {
                        Button {
                            label: "Pick a file…".to_string(),
                            variant: ButtonVariant::Secondary,
                            on_press: move |_| picking.set(true),
                        },
                    },
                },
            },
            box {
                style: groups(),
                Group {
                    title: "Breadcrumbs".to_string(),
                    Breadcrumbs {
                        items: trail(),
                        on_select: move |i: usize| chosen.set(format!("Breadcrumbs › {}", trail()[i])),
                    },
                },
                Group {
                    title: "Pagination".to_string(),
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
                title: "Pick a file".to_string(),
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

/// The selections the data views write, kept outside the tab so switching away keeps them.
#[derive(Clone, Copy)]
struct Data {
    item: Signal<usize>,
    marked: Signal<HashSet<usize>>,
    expanded: Signal<HashSet<String>>,
    node: Signal<Option<String>>,
    process: Signal<usize>,
    activated: Signal<String>,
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
                style: data_row(),
                Panel {
                    title: "List · 100 000 rows".to_string(),
                    style: sized(24),
                    List {
                        count: 100_000,
                        selected: item,
                        marked: Some(marked),
                        render: move |i| text(format!("Item {i}")).into(),
                        on_activate: move |i: usize| activated.set(format!("item {i}")),
                        style: grow(),
                    },
                },
                Panel {
                    title: "Tree".to_string(),
                    style: sized(24),
                    Tree {
                        nodes: project(),
                        expanded: expanded,
                        selected: node,
                        on_activate: move |id: String| activated.set(id),
                        style: grow(),
                    },
                },
                Panel {
                    title: format!("Table · 10 000 rows × {} columns", 4 + SAMPLES),
                    style: sized(44),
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
                        style: grow(),
                    },
                },
            },
            Label {
                text: format!(
                    "Enter on a row activates it · last activated: {} · {} list rows marked",
                    activated.get(),
                    marked.with(HashSet::len),
                ),
                tone: LabelTone::Muted,
            },
        }
    }
}

fn data_row() -> Style {
    let mut style = row();
    style.merge(&fill());
    style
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

fn viewers() -> Style {
    let mut style = fill();
    style.gap(FlexGap::new(0, 4));
    style
}

fn viewer(width: u16) -> Style {
    let mut style = column(width);
    style.min_height(Length::Cells(0));
    style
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
                    title: "Label tones".to_string(),
                    box {
                        style: row(),
                        Label { text: "Default".to_string() },
                        Label { text: "Muted".to_string(), tone: LabelTone::Muted },
                    },
                },
                Group {
                    title: "Emphasis".to_string(),
                    box {
                        style: row(),
                        Label { text: "Bold".to_string(), style: styled(|s| s.bold(true)) },
                        Label { text: "Italic".to_string(), style: styled(|s| s.italic(true)) },
                        Label { text: "Underlined".to_string(), style: styled(|s| s.underline(true)) },
                        Label { text: "Struck".to_string(), style: styled(|s| s.strikethrough(true)) },
                        Label { text: "Dim".to_string(), style: styled(|s| s.dim(true)) },
                    },
                },
            },
            box {
                style: viewers(),
                box {
                    style: viewer(46),
                    Label { text: "Code view".to_string(), style: heading() },
                    CodeView {
                        count: count,
                        line: move |i: usize| snippet.with(|lines: &Vec<String>| highlight(&lines[i])),
                        style: fill(),
                    },
                },
                box {
                    style: viewer(44),
                    Label { text: "Markdown view".to_string(), style: heading() },
                    MarkdownView {
                        source: NOTES.to_string(),
                        on_link: move |url: String| {
                            if let Some(toaster) = toaster {
                                toaster.show(Toast {
                                    title: "Link clicked".to_string(),
                                    description: url,
                                    tone: Tone::Default,
                                });
                            }
                        },
                        style: fill(),
                    },
                },
            },
            box {
                style: groups(),
            Group {
                title: "Dividers".to_string(),
                box {
                    style: column(30),
                    Label { text: "Above".to_string(), tone: LabelTone::Muted },
                    Divider {},
                    box {
                        style: row(),
                        Label { text: "Left".to_string(), tone: LabelTone::Muted },
                        Divider { orientation: Orientation::Vertical },
                        Label { text: "Right".to_string(), tone: LabelTone::Muted },
                    },
                },
            },
            Group {
                title: "Status bar".to_string(),
                StatusBar {
                    style: sized(60),
                    left: fragment([
                        view! { KeyHint { key: "enter".to_string(), label: "open".to_string() } },
                        view! { KeyHint { key: "/".to_string(), label: "search".to_string() } },
                    ]),
                    right: view! { text("3 unread") },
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
    let last = state(String::from("nothing yet"));
    let fields = Fields {
        name: state(String::new()),
        password: state(String::new()),
        subscribe: state(true),
        alerts: state(false),
        plan: state(0),
        size: state(1),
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
                tab.set(2);
                modal.set(true);
            }
            Some(_) => quitting.set(true),
        }
    };

    view! {
        Toaster {
            box {
                style: screen(),
                box {
                    style: page(),
                    box {
                        style: header(),
                        Label { text: "tuidom-components".to_string(), style: heading() },
                        Label {
                            text: "every component, under one theme".to_string(),
                            tone: LabelTone::Muted,
                        },
                    },
                    Tabs {
                        tabs: sections(),
                        selected: tab,
                        style: fill(),
                        match tab.get() {
                            0 => { buttons(last) },
                            1 => { inputs(fields) },
                            2 => { containers(ratio, modal, palette) },
                            3 => Feedback { progress: progress, log: log },
                            4 => { navigation(chosen) },
                            5 => { data(data_state) },
                            _ => { text_section() },
                        }
                    },
                },
                StatusBar {
                    left: fragment([
                        view! { KeyHint { key: "tab".to_string(), label: "focus".to_string() } },
                        view! { KeyHint { key: "←/→".to_string(), label: "sections".to_string() } },
                        view! { KeyHint { key: "t".to_string(), label: "theme".to_string() } },
                        view! { KeyHint { key: "ctrl-p".to_string(), label: "commands".to_string() } },
                        view! { KeyHint { key: "?".to_string(), label: "keys".to_string() } },
                        view! { KeyHint { key: "q".to_string(), label: "quit".to_string() } },
                    ]),
                    right: view! { text(if dark.get() { "dark theme" } else { "light theme" }) },
                },
                KeyHelp { open: help, groups: key_groups() },
                CommandPalette {
                    open: palette,
                    commands: palette_commands(),
                    placeholder: "Type a command".to_string(),
                    on_select: Callback::new(run_command),
                },
            }
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(showcase).run().await
}
