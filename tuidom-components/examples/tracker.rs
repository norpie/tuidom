//! A small task tracker built from `tuidom-components`, under the default theme. The tasks are
//! generated at start and kept in memory.
//!
//! Tab / Shift-Tab   — move focus (hovering focuses too)
//! Up / Down, PageUp / PageDown, Home / End — move through the projects or the tasks
//! Left / Right      — collapse or expand a project group; switch tabs while the tab strip is focused
//! Enter             — open the highlighted task in Details
//! Right press, Shift-F10 — open, finish or delete a task from its row; deleting asks first
//! Space, Shift+arrows — mark tasks, which the row menu can mark done together
//! Ctrl-A / Escape   — mark every task in view, or clear the marks
//! s / Shift-S, click a header — sort the tasks by the next column or that one, or flip the order
//! Drag a header line — resize the column before it
//! Mouse drag        — move the divider between the projects and the tasks
//! Ctrl-P            — the command palette: tasks, projects to show, keys, quit
//! n                 — new task (outside a text field)
//! ?                 — the key list (outside a text field)
//! q                 — quit (outside a text field)

use std::cmp::Ordering;
use std::collections::HashSet;
use std::iter;
use tuidom::Document;
use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{AlignItems, EdgeInsets, FlexDirection, FlexGap, Length, Overflow, Style};
use tuidom_components::{
    Button, ButtonProps, ButtonVariant, Checkbox, CheckboxProps, Column, CommandPalette,
    CommandPaletteProps, ConfirmDialog, ConfirmDialogProps, ContextMenu, ContextMenuProps, KeyHint,
    KeyHintProps, Label, LabelProps, LabelTone, MenuBar, MenuBarMenu, MenuBarProps, MenuItem,
    Modal, ModalProps, Panel, PanelProps, ProgressBar, ProgressBarProps, RadioGroup,
    RadioGroupProps, Select, SelectProps, Side, Sort, Split, SplitProps, StatusBar, StatusBarProps,
    Table, TableProps, Tabs, TabsProps, TextInput, TextInputProps, Theme, Toast, Toaster,
    ToasterHandle, ToasterProps, Tone, Tooltip, TooltipProps, Tree, TreeNode, TreeProps,
    install_theme, use_toaster,
};
use tuidom_ui::{
    App, Callback, Derived, Signal, View, component, derived, effect, fragment, state,
    use_document, view,
};

const GROUPS: [(&str, &[&str]); 3] = [
    ("Engineering", &["Engine", "Framework", "Components"]),
    ("Design", &["Website", "Docs"]),
    ("Operations", &["Infrastructure", "Release"]),
];
const STATUSES: [&str; 4] = ["Todo", "In progress", "Review", "Done"];
const DONE: usize = 3;
const PRIORITIES: [&str; 3] = ["Low", "Medium", "High"];
const PEOPLE: [&str; 6] = ["Ana", "Bram", "Chen", "Dana", "Emil", "Fatima"];
const VERBS: [&str; 8] = [
    "Fix", "Add", "Refactor", "Document", "Test", "Review", "Measure", "Remove",
];
const SUBJECTS: [&str; 12] = [
    "the layout cache",
    "scroll chaining",
    "the theme switch",
    "focus rings",
    "toast stacking",
    "table headers",
    "wide glyphs",
    "the release notes",
    "keyboard paging",
    "the landing page",
    "border charsets",
    "the build cache",
];
const TASKS: u32 = 2000;

#[derive(Debug, Clone, PartialEq)]
struct Task {
    id: u32,
    /// A project's id, `group/project`.
    project: String,
    title: String,
    status: usize,
    priority: usize,
    assignee: usize,
    blocked: bool,
}

fn slug(name: &str) -> String {
    name.to_lowercase()
}

fn project_id(group: &str, project: &str) -> String {
    format!("{}/{}", slug(group), slug(project))
}

fn project_ids() -> Vec<String> {
    GROUPS
        .iter()
        .flat_map(|(group, projects)| projects.iter().map(|p| project_id(group, p)))
        .collect()
}

/// The display name of a group or project id.
fn name_of(id: &str) -> String {
    GROUPS
        .iter()
        .flat_map(|(group, projects)| {
            iter::once((slug(group), group.to_string())).chain(
                projects
                    .iter()
                    .map(move |p| (project_id(group, p), format!("{group} › {p}"))),
            )
        })
        .find(|(candidate, _)| candidate == id)
        .map_or_else(|| "All projects".to_string(), |(_, name)| name)
}

fn in_scope(task: &Task, scope: Option<&str>) -> bool {
    match scope {
        None => true,
        Some(scope) => {
            task.project == scope
                || task
                    .project
                    .strip_prefix(scope)
                    .is_some_and(|rest| rest.starts_with('/'))
        }
    }
}

fn seed() -> Vec<Task> {
    let projects = project_ids();
    (0..TASKS)
        .map(|id| {
            let n = id as usize;
            Task {
                id: id + 1,
                project: projects[(n * 7 + n / 5) % projects.len()].clone(),
                title: format!(
                    "{} {}",
                    VERBS[(n * 5) % VERBS.len()],
                    SUBJECTS[(n * 7 + n / 3) % SUBJECTS.len()]
                ),
                status: (n * 3 + n / 11) % STATUSES.len(),
                priority: (n + n / 4) % PRIORITIES.len(),
                assignee: (n * 11) % PEOPLE.len(),
                blocked: n.is_multiple_of(17),
            }
        })
        .collect()
}

fn project_tree() -> Vec<TreeNode> {
    GROUPS
        .iter()
        .map(|(group, projects)| {
            TreeNode::new(slug(group), *group).with_children(
                projects
                    .iter()
                    .map(|p| TreeNode::new(project_id(group, p), *p))
                    .collect(),
            )
        })
        .collect()
}

fn options(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// Two tasks in the order of the table's `column`.
fn compare(a: &Task, b: &Task, column: usize) -> Ordering {
    match column {
        0 => a.id.cmp(&b.id),
        1 => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        2 => a.status.cmp(&b.status),
        3 => a.priority.cmp(&b.priority),
        _ => PEOPLE[a.assignee].cmp(PEOPLE[b.assignee]),
    }
}

fn task_columns() -> Vec<Column> {
    vec![
        Column::new("ID", 6).sortable(),
        Column::new("Title", 34).sortable(),
        Column::new("Status", 11).sortable(),
        Column::new("Priority", 10).sortable(),
        Column::new("Assignee", 10).sortable(),
    ]
}

/// The fields of a task's form, bound to the inputs.
#[derive(Clone, Copy)]
struct Form {
    title: Signal<String>,
    status: Signal<usize>,
    priority: Signal<usize>,
    assignee: Signal<usize>,
    blocked: Signal<bool>,
    /// Set by a save the form failed, so its errors show only after one.
    tried: Signal<bool>,
}

impl Form {
    fn new() -> Self {
        Form {
            title: state(String::new()),
            status: state(0),
            priority: state(1),
            assignee: state(0),
            blocked: state(false),
            tried: state(false),
        }
    }

    fn title_error(&self) -> String {
        if self.tried.get() && self.title.get().trim().is_empty() {
            "A task needs a title".to_string()
        } else {
            String::new()
        }
    }

    fn load(&self, task: &Task) {
        self.title.set(task.title.clone());
        self.status.set(task.status);
        self.priority.set(task.priority);
        self.assignee.set(task.assignee);
        self.blocked.set(task.blocked);
        self.tried.set(false);
    }

    fn clear(&self) {
        self.title.set(String::new());
        self.status.set(0);
        self.priority.set(1);
        self.assignee.set(0);
        self.blocked.set(false);
        self.tried.set(false);
    }

    fn write(&self, task: &mut Task) {
        task.title = self.title.get().trim().to_string();
        task.status = self.status.get();
        task.priority = self.priority.get();
        task.assignee = self.assignee.get();
        task.blocked = self.blocked.get();
    }
}

/// Everything the screen reads and writes, `Copy` so every handler can take it along.
#[derive(Clone, Copy)]
struct Tracker {
    tasks: Signal<Vec<Task>>,
    next_id: Signal<u32>,
    expanded: Signal<HashSet<String>>,
    /// The tree's selection: a group or a project.
    scope: Signal<Option<String>>,
    sort: Signal<Option<Sort>>,
    /// The task table's column widths, kept here so a drag outlives switching tabs.
    widths: Signal<Vec<u16>>,
    /// Indices into `tasks` of the ones in scope, in table order.
    visible: Derived<Vec<usize>>,
    /// Tasks in scope that are done, and all of them.
    progress: Derived<(usize, usize)>,
    row: Signal<usize>,
    /// Rows of the table marked for a bulk action, as indices into `visible`.
    marked: Signal<HashSet<usize>>,
    tab: Signal<usize>,
    editing: Signal<Option<u32>>,
    details: Form,
    draft: Form,
    creating: Signal<bool>,
    /// The task the delete confirmation is asking about.
    deleting: Signal<Option<u32>>,
    confirming: Signal<bool>,
    help: Signal<bool>,
    palette: Signal<bool>,
    ratio: Signal<f64>,
    toaster: Option<ToasterHandle>,
}

impl Tracker {
    fn new(toaster: Option<ToasterHandle>) -> Self {
        let tasks = state(seed());
        let scope = state(Some(slug(GROUPS[0].0)));
        let sort: Signal<Option<Sort>> = state(None);
        let visible: Derived<Vec<usize>> = derived(move || {
            let scope = scope.get();
            let sort = sort.get();
            tasks.with(|tasks| {
                let mut visible: Vec<usize> = tasks
                    .iter()
                    .enumerate()
                    .filter(|(_, task)| in_scope(task, scope.as_deref()))
                    .map(|(i, _)| i)
                    .collect();
                if let Some(sort) = sort {
                    visible.sort_by(|&a, &b| {
                        let order = compare(&tasks[a], &tasks[b], sort.column);
                        if sort.descending {
                            order.reverse()
                        } else {
                            order
                        }
                    });
                }
                visible
            })
        });
        let progress = derived(move || {
            let visible = visible.get();
            let done = tasks.with(|tasks| {
                visible
                    .iter()
                    .filter(|&&i| tasks.get(i).is_some_and(|t| t.status == DONE))
                    .count()
            });
            (done, visible.len())
        });
        Tracker {
            tasks,
            next_id: state(TASKS + 1),
            expanded: state(HashSet::from([slug(GROUPS[0].0)])),
            scope,
            sort,
            widths: state(Vec::new()),
            visible,
            progress,
            row: state(0),
            marked: state(HashSet::new()),
            tab: state(0),
            editing: state(None),
            details: Form::new(),
            draft: Form::new(),
            creating: state(false),
            deleting: state(None),
            confirming: state(false),
            help: state(false),
            palette: state(false),
            ratio: state(0.22),
            toaster,
        }
    }

    fn task_at(&self, row: usize) -> Option<Task> {
        let index = self.visible.try_with(|v| v.get(row).copied()).flatten()?;
        self.tasks.with(|tasks| tasks.get(index).cloned())
    }

    fn cell(&self, row: usize, column: usize) -> String {
        let Some(task) = self.task_at(row) else {
            return String::new();
        };
        match column {
            0 => format!("T-{}", task.id),
            1 if task.blocked => format!("{} (blocked)", task.title),
            1 => task.title,
            2 => STATUSES[task.status].to_string(),
            3 => PRIORITIES[task.priority].to_string(),
            _ => PEOPLE[task.assignee].to_string(),
        }
    }

    fn notify(&self, title: String, tone: Tone) {
        if let Some(toaster) = self.toaster {
            toaster.show(Toast {
                title,
                description: String::new(),
                tone,
            });
        }
    }

    fn open(&self, row: usize) {
        if let Some(task) = self.task_at(row) {
            self.details.load(&task);
            self.editing.set(Some(task.id));
            self.tab.set(1);
        }
    }

    fn save(&self) {
        let Some(id) = self.editing.get() else {
            return;
        };
        if self.details.title.get().trim().is_empty() {
            self.details.tried.set(true);
            self.notify("A task needs a title".to_string(), Tone::Warning);
            return;
        }
        let details = self.details;
        self.tasks.update(|tasks| {
            if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
                details.write(task);
            }
        });
        self.notify(format!("Saved T-{id}"), Tone::Success);
    }

    fn ask_delete(&self, id: u32) {
        self.deleting.set(Some(id));
        self.confirming.set(true);
    }

    fn delete(&self, id: u32) {
        self.tasks.update(|tasks| tasks.retain(|t| t.id != id));
        if self.editing.get() == Some(id) {
            self.editing.set(None);
            self.tab.set(0);
        }
        self.notify(format!("Deleted T-{id}"), Tone::Destructive);
    }

    fn mark_done(&self, row: usize) {
        let Some(task) = self.task_at(row) else {
            return;
        };
        self.tasks.update(|tasks| {
            if let Some(task) = tasks.iter_mut().find(|t| t.id == task.id) {
                task.status = DONE;
            }
        });
        // Saving the open form would otherwise put the old status back.
        if self.editing.get() == Some(task.id) {
            self.details.status.set(DONE);
        }
        self.notify(format!("Marked T-{} done", task.id), Tone::Success);
    }

    fn mark_marked_done(&self) {
        let ids: HashSet<u32> = self
            .marked
            .get()
            .into_iter()
            .filter_map(|row| self.task_at(row))
            .map(|task| task.id)
            .collect();
        self.tasks.update(|tasks| {
            for task in tasks.iter_mut().filter(|t| ids.contains(&t.id)) {
                task.status = DONE;
            }
        });
        if self.editing.get().is_some_and(|id| ids.contains(&id)) {
            self.details.status.set(DONE);
        }
        self.marked.set(HashSet::new());
        self.notify(format!("Marked {} tasks done", ids.len()), Tone::Success);
    }

    fn start_new(&self) {
        self.draft.clear();
        self.creating.set(true);
    }

    /// A new task lands in the selected project, or a group's first project.
    fn create(&self) {
        let scope = self.scope.get().unwrap_or_default();
        let projects = project_ids();
        let Some(project) = projects
            .iter()
            .find(|p| **p == scope || p.starts_with(&format!("{scope}/")))
            .or(projects.first())
            .cloned()
        else {
            return;
        };
        let id = self.next_id.get();
        let mut task = Task {
            id,
            project,
            title: String::new(),
            status: 0,
            priority: 0,
            assignee: 0,
            blocked: false,
        };
        self.draft.write(&mut task);
        self.tasks.update(|tasks| tasks.push(task));
        self.next_id.set(id + 1);
        self.creating.set(false);
        self.notify(format!("Created T-{id}"), Tone::Success);
    }
}

fn screen() -> Style {
    let mut style = Style::new();
    style.width(Length::Percent(100.0));
    style.height(Length::Percent(100.0));
    style.flex_direction(FlexDirection::Column);
    style
}

fn menu_bar() -> Style {
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style
}

fn body() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.flex_basis(Length::Cells(0));
    style.overflow(Overflow::Clip);
    style
}

fn pane() -> Style {
    let mut style = grow();
    style.flex_direction(FlexDirection::Column);
    style.padding(EdgeInsets::new(1, 1, 0, 1));
    style.gap(FlexGap::new(1, 0));
    style
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

fn row() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 2));
    style.align_items(AlignItems::FlexStart);
    style
}

fn sized(width: u16) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(width));
    style
}

/// The look of a field's own label, for the radio group, which draws none.
fn bold() -> Style {
    let mut style = Style::new();
    style.bold(true);
    style
}

/// Grows into the space its column has left, and no further. A column item otherwise floors at
/// its content, and the task table would be as tall as every task it holds.
fn grow() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.min_height(Length::Cells(0));
    style
}

fn grow_column() -> Style {
    let mut style = grow();
    style.flex_direction(FlexDirection::Column);
    style
}

fn file_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("New task").hint("n"),
        MenuItem::new("Quit").hint("q").separated(),
    ]
}

fn task_items(editing: bool) -> Vec<MenuItem> {
    let item = |label: &str| {
        let item = MenuItem::new(label);
        if editing { item } else { item.disabled() }
    };
    vec![item("Save"), item("Delete")]
}

/// The actions on a task row, none when no task was pressed, with one for the marked tasks
/// while `marked` of them are.
fn row_items(task: Option<Task>, marked: usize) -> Vec<MenuItem> {
    let Some(task) = task else {
        return Vec::new();
    };
    let done = MenuItem::new("Mark done");
    let mut items = vec![
        MenuItem::new("Open").hint("enter"),
        if task.status == DONE {
            done.disabled()
        } else {
            done
        },
    ];
    if marked > 0 {
        items.push(MenuItem::new(format!("Mark {marked} marked done")));
    }
    items.push(MenuItem::new("Delete").separated());
    items
}

/// Every scope the tree can select, all projects first, then each group and its projects.
fn scopes() -> Vec<Option<String>> {
    iter::once(None)
        .chain(GROUPS.iter().flat_map(|(group, projects)| {
            iter::once(Some(slug(group))).chain(projects.iter().map(|p| Some(project_id(group, p))))
        }))
        .collect()
}

/// The palette's commands: the task actions, a "Show" for each scope, then keys and quit.
fn palette_commands(editing: bool) -> Vec<MenuItem> {
    let mut commands = vec![MenuItem::new("New task").hint("n")];
    commands.extend(task_items(editing).into_iter().map(|item| {
        let label = format!("{} task", item.label);
        MenuItem { label, ..item }
    }));
    for (i, scope) in scopes().iter().enumerate() {
        let item = MenuItem::new(format!(
            "Show {}",
            name_of(&scope.clone().unwrap_or_default())
        ));
        commands.push(if i == 0 { item.separated() } else { item });
    }
    commands.push(MenuItem::new("Keys").hint("?").separated());
    commands.push(MenuItem::new("Quit").hint("q"));
    commands
}

fn help_items() -> Vec<MenuItem> {
    vec![MenuItem::new("Keys").hint("?")]
}

fn form(form: Form) -> View {
    view! {
        box {
            style: column(),
            TextInput {
                value: form.title,
                label: "Title".to_string(),
                placeholder: "What needs doing".to_string(),
                error: form.title_error(),
                style: sized(44),
            },
            box {
                style: row(),
                box {
                    style: column(),
                    Select {
                        options: options(&STATUSES),
                        selected: form.status,
                        label: "Status".to_string(),
                    },
                    Select {
                        options: options(&PEOPLE),
                        selected: form.assignee,
                        label: "Assignee".to_string(),
                    },
                },
                box {
                    style: column(),
                    Label { text: "Priority".to_string(), style: bold() },
                    RadioGroup { options: options(&PRIORITIES), selected: form.priority },
                },
            },
            Checkbox { checked: form.blocked, label: "Blocked".to_string() },
        }
    }
}

fn tasks_pane(app: Tracker) -> View {
    let actions = state(Vec::new());
    view! {
        box {
            style: pane(),
            Label {
                text: format!(
                    "{} · {} tasks, {} done",
                    name_of(&app.scope.get().unwrap_or_default()),
                    app.progress.get().1,
                    app.progress.get().0,
                ),
                tone: LabelTone::Muted,
            },
            // A right press selects its row before the menu opens, so the actions use `app.row`.
            ContextMenu {
                items: actions.get(),
                on_open: move |_| {
                    let marked = app.marked.with(HashSet::len);
                    actions.set(row_items(app.task_at(app.row.get()), marked));
                },
                on_select: move |action: usize| {
                    let row = app.row.get();
                    let bulk = !app.marked.with(HashSet::is_empty);
                    match action {
                        0 => app.open(row),
                        1 => app.mark_done(row),
                        2 if bulk => app.mark_marked_done(),
                        _ => {
                            if let Some(task) = app.task_at(row) {
                                app.ask_delete(task.id);
                            }
                        }
                    }
                },
                style: grow_column(),
                Table {
                    columns: task_columns(),
                    count: app.visible.get().len(),
                    cell: move |(row, column): (usize, usize)| app.cell(row, column),
                    selected: app.row,
                    marked: Some(app.marked),
                    sort: Some(app.sort),
                    widths: Some(app.widths),
                    on_activate: move |row: usize| app.open(row),
                    style: grow(),
                },
            },
        }
    }
}

fn details_pane(app: Tracker) -> View {
    view! {
        box {
            style: pane(),
            match app.editing.get() {
                None => Label {
                    text: "Press Enter on a task in Tasks to edit it here.".to_string(),
                    tone: LabelTone::Muted,
                },
                Some(id) => Panel {
                    title: format!("T-{id}"),
                    { form(app.details) },
                    box {
                        style: row(),
                        Tooltip {
                            text: "Keep these changes".to_string(),
                            side: Side::Below,
                            Button { label: "Save".to_string(), on_press: move |_| app.save() },
                        },
                        Tooltip {
                            text: "Remove the task for good".to_string(),
                            side: Side::Below,
                            Button {
                                label: "Delete".to_string(),
                                variant: ButtonVariant::Destructive,
                                on_press: move |_| app.ask_delete(id),
                            },
                        },
                    },
                },
            }
        }
    }
}

fn new_task_modal(app: Tracker) -> View {
    view! {
        Modal {
            open: app.creating,
            title: "New task".to_string(),
            { form(app.draft) },
            box {
                style: row(),
                Button {
                    label: "Create".to_string(),
                    disabled: app.draft.title.get().trim().is_empty(),
                    on_press: move |_| app.create(),
                },
                Button {
                    label: "Cancel".to_string(),
                    variant: ButtonVariant::Secondary,
                    on_press: move |_| app.creating.set(false),
                },
            },
        }
    }
}

fn delete_dialog(app: Tracker) -> View {
    let id = move || {
        app.deleting
            .get()
            .map_or_else(String::new, |id| format!("T-{id}"))
    };
    view! {
        ConfirmDialog {
            open: app.confirming,
            title: format!("Delete {}?", id()),
            message: format!("{} and its details are removed for good.", id()),
            confirm_label: "Delete".to_string(),
            destructive: true,
            on_result: move |confirmed| {
                if let Some(id) = app.deleting.get().filter(|_| confirmed) {
                    app.delete(id);
                }
            },
        }
    }
}

fn help_modal(app: Tracker) -> View {
    let lines = [
        "Tab / Shift-Tab   move focus",
        "Up / Down         move through projects or tasks",
        "Left / Right      collapse or expand a group, or switch tabs",
        "Enter             open the highlighted task",
        "Right press       task actions, or Shift-F10",
        "s / Shift-S       sort the tasks by the next column, or flip it",
        "n                 new task",
        "Ctrl-P            the command palette",
        "q                 quit",
    ];
    view! {
        Modal {
            open: app.help,
            title: "Keys".to_string(),
            each _, line in lines {
                Label { text: line.to_string() }
            },
            Button { label: "Close".to_string(), on_press: move |_| app.help.set(false) },
        }
    }
}

fn command_palette(app: Tracker, doc: Document) -> View {
    let scopes = scopes();
    let first_scope = 3;
    let run = move |index: usize| match index {
        0 => app.start_new(),
        1 => app.save(),
        2 => {
            if let Some(id) = app.editing.get() {
                app.ask_delete(id);
            }
        }
        i if i < first_scope + scopes.len() => {
            app.scope.set(scopes[i - first_scope].clone());
            app.tab.set(0);
        }
        i if i == first_scope + scopes.len() => app.help.set(true),
        _ => doc.quit(),
    };
    view! {
        CommandPalette {
            open: app.palette,
            commands: palette_commands(app.editing.get().is_some()),
            placeholder: "Type a command".to_string(),
            on_select: Callback::new(run),
        }
    }
}

/// The key hints, and the share of tasks in scope that are done.
#[component(reactive)]
fn StatusLine(progress: (usize, usize)) -> View {
    let done = derived!(progress.0);
    let total = derived!(progress.1);
    let share = derived!(if total == 0 {
        0.0
    } else {
        done as f64 / total as f64
    });
    view! {
        StatusBar {
            left: fragment([
                view! { KeyHint { key: "tab".to_string(), label: "focus".to_string() } },
                view! { KeyHint { key: "enter".to_string(), label: "open".to_string() } },
                view! { KeyHint { key: "n".to_string(), label: "new".to_string() } },
                view! { KeyHint { key: "?".to_string(), label: "keys".to_string() } },
                view! { KeyHint { key: "q".to_string(), label: "quit".to_string() } },
            ]),
            right: fragment([
                view! { ProgressBar { value: share, tone: Tone::Success, style: sized(20) } },
                view! { text("{done}/{total} done") },
            ]),
        }
    }
}

#[component]
fn Screen() -> View {
    let app = Tracker::new(use_toaster());

    effect(move || {
        app.scope.get();
        app.sort.get();
        app.row.set(0);
    });
    // The marks are row indices, which mean other tasks once the rows change.
    effect(move || {
        app.visible.get();
        app.marked.set(HashSet::new());
    });

    let doc = use_document().expect("a component body has a document");
    let keys = doc.clone();
    doc.on_key_press(doc.root(), move |key| {
        if app.creating.get() || app.help.get() {
            return;
        }
        if key.code == KeyCode::Char('p') && key.modifiers == KeyModifiers::CONTROL {
            app.palette.set(true);
            return;
        }
        if key.edits_input() {
            return;
        }
        match key.code {
            KeyCode::Char('n') => app.start_new(),
            KeyCode::Char('?') => app.help.set(true),
            KeyCode::Char('q') => keys.quit(),
            _ => {}
        }
    })
    .expect("registering the key handler");
    let quit = doc.clone();

    view! {
        box {
            style: screen(),
            box {
                style: menu_bar(),
                MenuBar {
                    menus: vec![
                        MenuBarMenu::new("File", file_items()),
                        MenuBarMenu::new("Task", task_items(app.editing.get().is_some())),
                        MenuBarMenu::new("Help", help_items()),
                    ],
                    on_select: move |pick: (usize, usize)| match pick {
                        (0, 0) => app.start_new(),
                        (0, _) => quit.quit(),
                        (1, 0) => app.save(),
                        (1, _) => {
                            if let Some(id) = app.editing.get() {
                                app.ask_delete(id);
                            }
                        }
                        _ => app.help.set(true),
                    },
                },
            },
            box {
                style: body(),
                Split {
                    ratio: app.ratio,
                    first: view! {
                        Panel {
                            title: "Projects".to_string(),
                            style: grow(),
                            Tree {
                                nodes: project_tree(),
                                expanded: app.expanded,
                                selected: app.scope,
                                on_activate: move |_: String| app.tab.set(0),
                                style: grow(),
                            },
                        }
                    },
                    second: view! {
                        Tabs {
                            tabs: options(&["Tasks", "Details"]),
                            selected: app.tab,
                            style: grow(),
                            match app.tab.get() {
                                0 => { tasks_pane(app) },
                                _ => { details_pane(app) },
                            }
                        }
                    },
                },
            },
            StatusLine { progress: app.progress },
            { new_task_modal(app) },
            { delete_dialog(app) },
            { help_modal(app) },
            { command_palette(app, doc.clone()) },
        }
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    App::new(|| {
        install_theme(Theme::default());
        view! {
            Toaster {
                Screen {}
            }
        }
    })
    .run()
    .await
}

#[cfg(test)]
mod tests {
    use tuidom::style::Color;
    use tuidom_ui::testing::Harness;

    use super::*;

    /// The row's text and how many cells the progress fill covers, told apart by its
    /// `--success` background.
    fn status(h: &mut Harness) -> (String, usize) {
        let mut swatch = Harness::new(1, 1, || {
            install_theme(Theme::default());
            let mut fill = Style::new();
            fill.background(Color::var("--success"));
            view! { box { style: fill.clone(), text(" ") } }
        });
        let success = swatch.cell(0, 0).map(|c| c.bg);
        let filled = (0..100)
            .filter(|&x| h.cell(x, 0).map(|c| c.bg) == success)
            .count();
        (h.row(0), filled)
    }

    #[test]
    fn the_status_line_follows_the_progress_it_is_given() {
        let progress = state((1, 4));
        let mut h = Harness::new(100, 1, move || {
            install_theme(Theme::default());
            view! { StatusLine { progress: progress } }
        });
        let hints = "  tab focus  enter open  n new  ? keys  q quit";
        let gap = " ".repeat(44);
        assert_eq!(status(&mut h), (format!("{hints}{gap}1/4 done"), 5));

        progress.set((3, 4));
        assert_eq!(status(&mut h), (format!("{hints}{gap}3/4 done"), 15));

        progress.set((0, 0));
        assert_eq!(status(&mut h), (format!("{hints}{gap}0/0 done"), 0));
    }

    #[test]
    fn a_task_rows_context_menu_marks_it_done() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let y = (0..40)
            .find(|&y| h.row(y).contains("Todo"))
            .expect("a task still to do");
        let line = h.row(y);
        let x = line[..line.find("T-").unwrap()].chars().count();

        h.right_click(x as i32, i32::from(y));
        h.click_text("Mark done");
        assert!(h.row(y).contains("Done"));
        assert!(!h.row(y).contains("Todo"));
    }

    #[test]
    fn marked_tasks_are_marked_done_together_from_the_row_menu() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let todo: Vec<u16> = (0..40)
            .filter(|&y| h.row(y).contains("Todo"))
            .take(2)
            .collect();
        assert_eq!(todo.len(), 2, "two tasks still to do");
        let line = h.row(todo[0]);
        let x = line[..line.find("T-").unwrap()].chars().count() as i32;
        for &y in &todo {
            h.click_with(x, i32::from(y), KeyModifiers::CONTROL);
        }

        h.right_click(x, i32::from(todo[0]));
        h.click_text("Mark 2 marked done");
        for &y in &todo {
            assert!(h.row(y).contains("Done"), "{:?}", h.row(y));
        }
        assert!(!h.screen().contains('✓'));
    }

    /// The titles of the task rows on screen, top to bottom.
    fn titles(h: &mut Harness) -> Vec<String> {
        (0..40)
            .map(|y| h.row(y))
            .filter(|row| row.contains("T-"))
            .map(|row| {
                let fields: Vec<&str> = row.split('│').collect();
                let id = fields.iter().position(|f| f.contains("T-")).unwrap();
                fields[id + 1]
                    .trim()
                    .trim_end_matches(" (blocked)")
                    .to_lowercase()
            })
            .collect()
    }

    #[test]
    fn a_click_on_a_header_sorts_the_tasks_by_it() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let unsorted = titles(&mut h);
        let mut ascending = unsorted.clone();
        ascending.sort();
        assert_ne!(unsorted, ascending, "the seed starts out of order");

        h.click_text("Title");
        let shown = titles(&mut h);
        assert!(shown.is_sorted(), "{shown:?}");
        assert!(h.screen().contains("Title ▲"));

        h.click_text("Title");
        let shown = titles(&mut h);
        assert!(shown.iter().rev().is_sorted(), "{shown:?}");
        assert!(h.screen().contains("Title ▼"));
    }

    #[test]
    fn deleting_from_a_task_rows_context_menu_asks_first() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let y = (0..40)
            .find(|&y| h.row(y).contains("T-1 "))
            .expect("the first task");
        let line = h.row(y);
        let x = line[..line.find("T-1 ").unwrap()].chars().count();

        h.right_click(x as i32, i32::from(y));
        h.click_text("Delete");
        assert!(h.screen().contains("Delete T-1?"));
        h.click_text("Cancel");
        assert!(!h.screen().contains("Delete T-1?"));
        assert!(h.row(y).contains("T-1 "));

        h.right_click(x as i32, i32::from(y));
        h.click_text("Delete");
        h.press(KeyCode::Tab);
        h.press(KeyCode::Enter);
        assert!(!h.screen().contains("T-1 "));
    }

    #[test]
    fn saving_without_a_title_shows_the_error_under_it_until_one_is_typed() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let error = "A task needs a title";
        let y = (0..40)
            .find(|&y| h.row(y).contains("T-"))
            .expect("a task row");
        let line = h.row(y);
        let x = line[..line.find("T-").unwrap()].chars().count();
        h.right_click(x as i32, i32::from(y));
        h.click_text("Open");
        h.click_text("Title");
        h.press_with(KeyCode::Char('a'), KeyModifiers::CONTROL);
        h.press(KeyCode::Backspace);
        assert!(h.find_text(error).is_none());

        h.click_text("Save");
        let (_, field) = h.find_text("What needs doing").unwrap();
        let (_, below) = h.find_text(error).expect("the title's error");
        assert_eq!(below, field + 1);
        h.click_text("Title");
        h.type_text("x");
        assert!(h.find_text(error).is_none());
    }

    #[test]
    fn a_resized_column_stays_resized_across_a_tab_switch() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let (title, y) = h.find_text("Title").unwrap();
        // The line before the title ends the ID column.
        h.drag((title - 2, y), &[(title + 2, y)]);
        assert_eq!(h.find_text("Title"), Some((title + 4, y)));

        h.click_text("Details");
        assert!(h.find_text("Title").is_none());
        h.click_text("Tasks");
        assert_eq!(h.find_text("Title"), Some((title + 4, y)));
    }

    #[test]
    fn the_task_table_fits_the_screen_and_scrolls() {
        let mut h = Harness::new(120, 30, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        assert!(h.row(29).contains("done"), "{:?}", h.row(29));
        assert!(h.find_text("T-1 ").is_some());
        h.click_text("T-1 ");
        h.press(KeyCode::End);
        assert!(h.find_text("T-1 ").is_none(), "{}", h.screen());
        assert!(h.row(29).contains("done"), "{:?}", h.row(29));
    }

    #[test]
    fn the_command_palette_shows_another_project() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        assert!(h.find_text("Design › Docs").is_none());

        h.press_with(KeyCode::Char('p'), KeyModifiers::CONTROL);
        h.type_text("docs");
        h.press(KeyCode::Enter);
        assert!(h.find_text("Design › Docs ·").is_some());
    }
}
