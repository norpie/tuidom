//! A small task tracker built from `tuidom-components`, laid out in the native style of
//! `docs/look-and-feel.md`: the projects in a sidebar, the tasks on the base, a footer of hints.
//! The tasks are generated at start and kept in memory.
//!
//! tab / shift+tab   — move focus (hovering focuses too)
//! up / down, pgup / pgdn, home / end — move through the projects or the tasks
//! left / right      — collapse or expand a project group; switch tabs while the tab strip is focused
//! enter             — open the highlighted task in Details
//! right press, shift+f10 — open, finish or delete a task from its row; deleting asks first
//! space, shift+arrows — mark tasks, which the row menu can mark done together
//! ctrl+a / esc      — mark every task in view, or clear the marks
//! s / shift+s, click a header — sort the tasks by the next column or that one, or flip the order
//! drag a header line — resize the column before it
//! ctrl+p            — the command palette: tasks, projects to show, keys, quit
//! n                 — new task (outside a text field)
//! ?                 — the key list (outside a text field)
//! q                 — quit (outside a text field)

use std::cmp::Ordering;
use std::collections::HashSet;
use std::iter;
use tuidom::Document;
use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style;
use tuidom::style::{Length, Style};
use tuidom_components::{
    Button, ButtonProps, ButtonVariant, Checkbox, CheckboxProps, Column, CommandPalette,
    CommandPaletteProps, ConfirmDialog, ConfirmDialogProps, ContextMenu, ContextMenuProps, Fact,
    FactLine, FactLineProps, KeyHelp, KeyHelpProps, KeyHint, KeyHintProps, Label, LabelProps,
    LabelTone, MenuItem, Modal, ModalProps, ProgressBar, ProgressBarProps, RadioGroup,
    RadioGroupProps, Select, SelectProps, Side, Sort, StatusBar, StatusBarProps, Table, TableProps,
    Tabs, TabsProps, TextInput, TextInputProps, Theme, Toast, Toaster, ToasterHandle, ToasterProps,
    Tone, Tooltip, TooltipProps, Tree, TreeNode, TreeProps, install_theme, use_toaster,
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

    /// Done rows step back to muted; blocked ones, which say so in their title, take the warning.
    fn tone(&self, row: usize) -> LabelTone {
        match self.task_at(row) {
            Some(task) if task.status == DONE => LabelTone::Muted,
            Some(task) if task.blocked => LabelTone::Warning,
            _ => LabelTone::Default,
        }
    }

    fn project_name(&self, id: u32) -> String {
        self.tasks
            .with(|tasks| {
                tasks
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| name_of(&t.project))
            })
            .unwrap_or_default()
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
    style! { width: 100%, height: 100%, flex_direction: row }
}

/// The projects beside the tasks, on a surface of their own. Fixed in width: the names are short,
/// and a `Split` would add a divider line only to resize them.
fn sidebar() -> Style {
    style! {
        width: 28,
        flex_shrink: 0,
        flex_direction: column,
        background: --card,
        padding: 1 2,
        gap: 1 0,
    }
}

fn main_column() -> Style {
    style! {
        flex_grow: 1,
        min_width: 0,
        min_height: 0,
        flex_direction: column,
        padding: 1 2 0 2,
        gap: 1 0,
    }
}

/// Grows into the space its column has left, and no further. A column item otherwise floors at
/// its content, and the task table would be as tall as every task it holds.
fn grow() -> Style {
    style! { flex_grow: 1, min_height: 0 }
}

fn pane() -> Style {
    style! { ..grow(), flex_direction: column, gap: 1 0 }
}

fn column() -> Style {
    style! { flex_direction: column }
}

fn row() -> Style {
    style! { gap: 0 2, align_items: flex_start }
}

fn sized(width: u16) -> Style {
    style! { width: (Length::Cells(width)) }
}

fn bold() -> Style {
    style! { bold: true }
}

fn muted() -> Style {
    style! { color: --muted-foreground }
}

fn empty_state() -> Style {
    style! { ..grow(), flex_direction: column, justify_content: center, align_items: center }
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

/// The palette's commands in three groups: the task actions, a "Show" for each scope, then keys
/// and quit.
fn palette_commands(editing: bool) -> Vec<MenuItem> {
    let open_task = |label: &str| {
        let item = MenuItem::new(label);
        if editing { item } else { item.disabled() }
    };
    let mut commands = vec![
        MenuItem::new("New task").hint("n").heading("Tasks"),
        open_task("Save task"),
        open_task("Delete task"),
    ];
    for (i, scope) in scopes().iter().enumerate() {
        let item = MenuItem::new(format!(
            "Show {}",
            name_of(&scope.clone().unwrap_or_default())
        ));
        commands.push(if i == 0 { item.heading("Show") } else { item });
    }
    commands.push(MenuItem::new("Keys").hint("?").heading("App"));
    commands.push(MenuItem::new("Quit").hint("q"));
    commands
}

fn key_groups() -> Vec<(String, Vec<(String, String)>)> {
    let group = |title: &str, keys: &[(&str, &str)]| {
        (
            title.to_string(),
            keys.iter()
                .map(|(key, action)| (key.to_string(), action.to_string()))
                .collect(),
        )
    };
    vec![
        group(
            "Move",
            &[
                ("tab / shift+tab", "move focus"),
                ("up / down", "move through projects or tasks"),
                ("pgup / pgdn", "move a page"),
                ("home / end", "go to the first or last"),
                ("left / right", "collapse or expand a group, or switch tabs"),
            ],
        ),
        group(
            "Tasks",
            &[
                ("enter", "open the highlighted task"),
                ("right press", "task actions, or shift+f10"),
                ("space", "mark a task, or shift+arrows"),
                ("ctrl+a / esc", "mark every task, or clear the marks"),
                ("s / shift+s", "sort by the next column, or flip it"),
                ("click a header", "sort by that column"),
                ("drag a header line", "resize the column before it"),
                ("n", "new task"),
            ],
        ),
        group(
            "App",
            &[("ctrl+p", "commands"), ("?", "keys"), ("q", "quit")],
        ),
    ]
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

/// A display name as a fact, its `›` separators drawn faint.
fn path_fact(name: &str) -> Fact {
    let mut names = name.split(" › ");
    let mut fact = Fact::new(names.next().unwrap_or_default()).tone(LabelTone::Default);
    for part in names {
        fact = fact
            .part(" › ", LabelTone::Faint)
            .part(part, LabelTone::Default);
    }
    fact
}

fn summary(app: Tracker) -> Vec<Fact> {
    let (done, total) = app.progress.get();
    vec![
        path_fact(&name_of(&app.scope.get().unwrap_or_default())),
        Fact::new(format!("{total} tasks")),
        Fact::new(format!("{done} done")),
    ]
}

fn tasks_pane(app: Tracker) -> View {
    let actions = state(Vec::new());
    view! {
        box {
            style: pane(),
            FactLine { facts: summary(app) },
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
                style: style! { ..grow(), flex_direction: column },
                Table {
                    columns: task_columns(),
                    count: app.visible.get().len(),
                    cell: move |(row, column): (usize, usize)| app.cell(row, column),
                    selected: app.row,
                    marked: Some(app.marked),
                    sort: Some(app.sort),
                    widths: Some(app.widths),
                    on_activate: move |row: usize| app.open(row),
                    row_tone: move |row: usize| app.tone(row),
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
                None => box {
                    style: empty_state(),
                    Label { text: "No task open".to_string(), tone: LabelTone::Muted },
                    KeyHint {
                        key: "enter".to_string(),
                        label: "on a task opens it here".to_string(),
                    },
                },
                Some(id) => box {
                    style: style! { flex_direction: column, gap: 1 0 },
                    box {
                        style: row(),
                        Label { text: format!("T-{id}"), style: bold() },
                        Label { text: app.project_name(id), tone: LabelTone::Muted },
                    },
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
            on_submit: move |_| {
                if !app.draft.title.get().trim().is_empty() {
                    app.create();
                }
            },
            { form(app.draft) },
            box {
                style: style! { justify_content: space_between, align_items: center, margin: 1 0 0 0 },
                box {
                    style: style! { gap: 0 2 },
                    KeyHint { key: "enter".to_string(), label: "create".to_string() },
                    KeyHint { key: "tab".to_string(), label: "next".to_string() },
                    KeyHint { key: "esc".to_string(), label: "cancel".to_string() },
                },
                box {
                    style: row(),
                    Button {
                        label: "Cancel".to_string(),
                        variant: ButtonVariant::Secondary,
                        on_press: move |_| app.creating.set(false),
                    },
                    Button {
                        label: "Create".to_string(),
                        disabled: app.draft.title.get().trim().is_empty(),
                        on_press: move |_| app.create(),
                    },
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
            placeholder: "Search commands".to_string(),
            on_select: Callback::new(run),
        }
    }
}

/// The share of tasks in scope that are done at the left, the screen's keys at the right.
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
                view! { ProgressBar { value: share, tone: Tone::Success, style: sized(20) } },
                view! { text("{done}/{total} done") { style: muted() } },
            ]),
            right: fragment([
                view! { KeyHint { key: "n".to_string(), label: "new".to_string() } },
                view! { KeyHint { key: "?".to_string(), label: "keys".to_string() } },
                view! { KeyHint { key: "ctrl+p".to_string(), label: "commands".to_string() } },
            ]),
            style: style! { padding: 0 },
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

    view! {
        box {
            style: screen(),
            box {
                style: sidebar(),
                Label { text: "Projects".to_string(), style: bold() },
                Tree {
                    nodes: project_tree(),
                    expanded: app.expanded,
                    selected: app.scope,
                    on_activate: move |_: String| app.tab.set(0),
                    style: grow(),
                },
            },
            box {
                style: main_column(),
                Tabs {
                    tabs: options(&["Tasks", "Details"]),
                    selected: app.tab,
                    style: style! { ..grow(), gap: 1 0 },
                    match app.tab.get() {
                        0 => { tasks_pane(app) },
                        _ => { details_pane(app) },
                    }
                },
                StatusLine { progress: app.progress },
            },
            { new_task_modal(app) },
            { delete_dialog(app) },
            KeyHelp { open: app.help, groups: key_groups() },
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
    use tuidom::headless::ScreenColor;
    use tuidom::style::Color;
    use tuidom_ui::testing::Harness;

    use super::*;

    /// How the default theme draws `color` when it is set as a background.
    fn swatch(color: &'static str) -> Option<ScreenColor> {
        let mut swatch = Harness::new(1, 1, move || {
            install_theme(Theme::default());
            let mut fill = Style::new();
            fill.background(Color::var(color));
            view! { box { style: fill.clone(), text(" ") } }
        });
        swatch.cell(0, 0).and_then(|c| c.bg)
    }

    /// The row's text and how many cells the progress fill covers, told apart by its
    /// `--success` background.
    fn status(h: &mut Harness) -> (String, usize) {
        let success = swatch("--success");
        let filled = (0..100)
            .filter(|&x| h.cell(x, 0).and_then(|c| c.bg) == success)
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
        let bar = " ".repeat(22);
        let gap = " ".repeat(40);
        let hints = "n new  ? keys  ctrl+p commands";
        assert_eq!(status(&mut h), (format!("{bar}1/4 done{gap}{hints}"), 5));

        progress.set((3, 4));
        assert_eq!(status(&mut h), (format!("{bar}3/4 done{gap}{hints}"), 15));

        progress.set((0, 0));
        assert_eq!(status(&mut h), (format!("{bar}0/0 done{gap}{hints}"), 0));
    }

    #[test]
    fn done_tasks_are_muted_and_blocked_ones_warn() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let color_of = |h: &mut Harness, text: &str| {
            let (x, y) = h.find_text(text).expect(text);
            h.cell(x, y).and_then(|c| c.fg)
        };
        // The selected row stays bright whatever its tone, so select one apart from these.
        h.click_text("T-3 ");
        let muted = swatch("--muted-foreground");
        let warning = swatch("--warning");
        assert_eq!(color_of(&mut h, "Review the release notes"), muted);
        assert_eq!(color_of(&mut h, "Fix the layout cache (blocked)"), warning);
        let plain = color_of(&mut h, "Remove border charsets");
        assert!(plain != muted && plain != warning, "{plain:?}");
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
    fn enter_in_the_new_task_modal_creates_the_task_and_closes_it() {
        let mut h = Harness::new(200, 40, || {
            install_theme(Theme::default());
            view! { Toaster { Screen {} } }
        });
        let count = |h: &mut Harness| {
            let screen = h.screen();
            let end = screen.find(" tasks").expect("the summary");
            screen[..end]
                .rsplit(' ')
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .expect("a task count")
        };
        let before = count(&mut h);
        h.press(KeyCode::Char('n'));
        assert!(h.find_text("New task").is_some());
        assert!(h.find_text("enter").is_some());

        h.press(KeyCode::Enter);
        assert!(h.find_text("New task").is_some(), "no title, no task");

        h.click_text("What needs doing");
        h.type_text("Ship the thing");
        h.press(KeyCode::Enter);
        assert!(h.find_text("New task").is_none());
        assert_eq!(count(&mut h), before + 1);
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
