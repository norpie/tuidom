#[cfg(test)]
mod tests;

use std::collections::HashSet;

use tuidom::event::MouseButton;
use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{Color, EdgeInsets, FlexDirection, Overflow, Style};
use tuidom_ui::{
    Callback, Children, NodeRef, Signal, View, component, derived, effect, on_mount, state,
    untracked, view, virtual_list, virtual_list_ref,
};

use crate::autofocus::focus_on_mount;
use crate::keys::{ListKeys, matches, resolve};
use crate::label::LabelTone;
use crate::list::{list_style, row_style};
use crate::marking::{Marking, gutter, gutter_style};
use crate::spinner::Spinner;
use crate::theme::use_shape;

/// One node of a [`Tree`]: an `id` unique within the tree, the `label` shown, and its
/// `children`.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct TreeNode {
    /// Names the node in a tree's `expanded` and `selected`, so it must be unique.
    pub id: String,
    /// The text shown for the node.
    pub label: String,
    /// The nodes under this one, shown while it is expanded.
    pub children: Vec<TreeNode>,
    /// Whether the node can expand while it has no children, for children loaded when it is
    /// first expanded. Clear it once the node is known to have none.
    pub expandable: bool,
    /// The color of the node's label while its row is not selected.
    pub tone: LabelTone,
    /// Muted text drawn after the label, such as a size or a reason. Empty means none.
    pub detail: String,
    /// Drawn instead of `label` when not empty, `label` staying the node's plain text. A span
    /// with no color takes the one the plain label would have, on the selected row too; a
    /// colored span keeps its own, unless that is `--foreground`, which is the row's text color
    /// and follows it.
    pub label_spans: Vec<Span>,
    /// Drawn instead of `detail` when not empty. A span with no color is muted, as `detail` is.
    pub detail_spans: Vec<Span>,
    /// Drawn between the node's marker and its label, in its own colors.
    pub mark: TreeMark,
}

/// What a [`TreeNode`] shows before its label, such as a status dot.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum TreeMark {
    /// Nothing; the label follows the marker.
    #[default]
    None,
    /// Text in spans of its own. The node's tone does not color it, and the selected row keeps
    /// its colors. The exception is `--foreground`, which [`LabelTone::Default`] is: that is the
    /// row's text color, so text or a spinner in it follows the row.
    Spans(Vec<Span>),
    /// A [`Spinner`](crate::Spinner) in the tone's color, for a node at work;
    /// [`LabelTone::Accent`] is a spinner's usual look. It turns while its row is in view and
    /// carries on when the tree is given new `nodes` that keep it in the same tone.
    Spinner(LabelTone),
}

impl TreeMark {
    /// `text` in `tone`'s color, such as a `●` in [`LabelTone::Success`].
    pub fn text(text: impl Into<String>, tone: LabelTone) -> Self {
        TreeMark::Spans(vec![Span::new(
            text,
            SpanStyle::default().color(Color::var(tone.variable())),
        )])
    }
}

impl TreeNode {
    /// A node with no children.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        TreeNode {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
            expandable: false,
            tone: LabelTone::Default,
            detail: String::new(),
            label_spans: Vec::new(),
            detail_spans: Vec::new(),
            mark: TreeMark::None,
        }
    }

    /// Gives the node `children`.
    pub fn with_children(mut self, children: Vec<TreeNode>) -> Self {
        self.children = children;
        self
    }

    /// Sets whether the node can expand before it has children.
    pub fn expandable(mut self, expandable: bool) -> Self {
        self.expandable = expandable;
        self
    }

    /// Colors the node's label, a status such as `Warning` or an ended node `Muted`.
    pub fn tone(mut self, tone: LabelTone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets the muted text drawn after the label.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Draws the label in `spans`, such as a path with its folders faint.
    pub fn label_spans(mut self, spans: Vec<Span>) -> Self {
        self.label_spans = spans;
        self
    }

    /// Draws the detail in `spans`, such as counts of lines added and removed.
    pub fn detail_spans(mut self, spans: Vec<Span>) -> Self {
        self.detail_spans = spans;
        self
    }

    /// Sets what is drawn before the label.
    pub fn mark(mut self, mark: TreeMark) -> Self {
        self.mark = mark;
        self
    }
}

/// A scrolling tree of `nodes`, one row per node shown. `expanded` holds the ids of the nodes
/// showing their children and `selected` the id of the selected node, both read and written.
///
/// Only the rows in view exist, so the tree can be large. A node with children is marked `▸`,
/// or `▾` while expanded, and each level is indented two cells. While the tree is focused, Up,
/// Down, PageUp, PageDown, Home and End move the selection over the rows shown, as in a
/// [`List`](crate::List), and a write of `selected` from the app scrolls to its row once the row
/// is shown. Right expands the selected node, or moves to its first child once expanded; Left
/// collapses it, or moves to its parent. Enter calls `on_activate` with the selected id. A click or a right press selects a row, and a click on its marker also expands or
/// collapses it. The selected row is drawn like a list's.
///
/// A node's `detail` is drawn muted after its label, and its [`mark`](TreeMark) between its
/// marker and its label, followed by a space. `label_spans` and `detail_spans` draw the label and
/// the detail in several styles.
///
/// A node can be given its children when it is first expanded instead of up front: one marked
/// [`expandable`](TreeNode::expandable) shows `▸` with no children yet, and `on_expand` is called
/// with its id when the tree expands it, for the app to add them to `nodes`. Until they arrive
/// the open node is labelled `loading…`. `on_expand` is called for every node the tree expands,
/// though not for one the app expands by writing `expanded`.
///
/// Given `marked`, nodes are marked by id as a list's rows are, over the rows shown, with the
/// mark column before the indentation. A marked node stays marked while its parent is collapsed.
///
/// The keys named here are the defaults: `keys`, or a [`ListKeys`] provided by an enclosing
/// scope, binds others.
///
/// `focus_ref` and `autofocus` are as a list's.
///
/// `style` is merged over the tree's own and must bound its height, as a list's must.
#[component]
pub fn Tree(
    nodes: Vec<TreeNode>,
    expanded: Signal<HashSet<String>>,
    selected: Signal<Option<String>>,
    #[prop(default)] on_activate: Callback<String>,
    #[prop(default)] on_expand: Callback<String>,
    #[prop(default)] marked: Option<Signal<HashSet<String>>>,
    #[prop(default)] keys: Option<ListKeys>,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, None);
    let keys = resolve(keys);
    let focused = state(false);
    let marking = Marking::new(marked);
    let shape = use_shape();
    let frame_ref = focus_ref;
    let list = virtual_list_ref();
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });
    let rows = derived(move || flatten(&nodes.get(), &expanded.get()));
    let current = move || {
        let id = selected.get();
        rows.get()
            .iter()
            .position(|row| Some(&row.id) == id.as_ref())
    };

    let select = move |index: usize| {
        if let Some(row) = rows.get().get(index) {
            selected.set(Some(row.id.clone()));
            list.scroll_into_view(index);
        }
    };
    let id_at = move |index: usize| rows.get().get(index).map(|row| row.id.clone());
    let on_expand = state(on_expand);
    let toggle = move |id: String| {
        // Expanding or collapsing renumbers the rows below, which a Shift run counts in.
        marking.end_run();
        let opened = expanded.with(|open| !open.contains(&id));
        expanded.update(|open| {
            if !open.remove(&id) {
                open.insert(id.clone());
            }
        });
        if opened && let Some(on_expand) = on_expand.try_get() {
            on_expand.call(id);
        }
    };
    let page = move || usize::from(frame_ref.layout().map_or(1, |l| l.scrollport.height).max(1));
    // Follows the rows only while the selected node is not among them, so expanding a node or
    // new `nodes` leaves a scrolled view alone once the selection has been shown.
    on_mount(move || {
        effect(move || {
            let id = selected.get();
            let index = untracked(|| {
                rows.with(|rows| rows.iter().position(|row| Some(&row.id) == id.as_ref()))
            });
            match index {
                Some(index) => {
                    list.scroll_into_view(index);
                }
                None => rows.with(|_| ()),
            }
        })
    });

    let content = Children::new(move || {
        virtual_list(
            move || rows.get().len(),
            move |i| {
                let row = move || rows.get().get(i).cloned().unwrap_or_default();
                // Rebuilds the mark only when it changes, not on every new `nodes`, which would
                // restart a spinner.
                let mark = derived(move || row().mark);
                view! {
                    box {
                        style: row_style(selected.get() == Some(row().id), focused.get(), 1, row().tone, shape.get().row),
                        on_click: move |ev| {
                            marking.clicked(current().unwrap_or(0), i, ev.modifiers, id_at);
                            select(i);
                            frame_ref.focus();
                        },
                        on_mouse_down: move |ev| {
                            if ev.button == MouseButton::Right {
                                select(i);
                                frame_ref.focus();
                            }
                        },
                        if marking.enabled() {
                            text(gutter(marking.is_marked(&row().id))) { style: gutter_style() }
                        },
                        text("  ".repeat(row().depth)),
                        box {
                            on_click: move |_| {
                                let row = row();
                                if row.branch {
                                    toggle(row.id);
                                }
                            },
                            text(row().marker()) { style: marker() },
                        },
                        match mark.get() {
                            TreeMark::None => {},
                            TreeMark::Spans(spans) => text(spaced(spans.clone())),
                            TreeMark::Spinner(tone) => Spinner { tone: tone, style: spinner_gap() },
                        },
                        text(row().label_content()),
                        if row().has_detail() {
                            text(row().detail_content()) { style: marker() }
                        },
                        if row().loading() {
                            text("  loading…") { style: marker() }
                        },
                    }
                }
            },
        )
        .style(list_style())
        .overscan(2)
        .list_ref(list)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_focus: move |_| focused.set(true),
            on_blur: move |_| focused.set(false),
            on_key_press: move |ev| {
                let rows = rows.get();
                let Some(last) = rows.len().checked_sub(1) else {
                    return;
                };
                let at = current().unwrap_or(0);
                let row = &rows[at];
                let id_at = |index: usize| rows.get(index).map(|row| row.id.clone());
                let keys = keys.get();
                let (code, modifiers) = (ev.code, ev.modifiers);
                let expand = matches(&keys.expand, code, modifiers);
                let collapse = matches(&keys.collapse, code, modifiers);
                if let Some((step, extend)) = keys.movement(code, modifiers) {
                    let Some(next) = step.apply(at, last, page()) else {
                        return;
                    };
                    marking.moved(at, next, extend, id_at);
                    select(next);
                } else if expand && row.open {
                    marking.end_run();
                    select(at + 1);
                } else if (expand && row.branch) || (collapse && row.open) {
                    toggle(row.id.clone());
                } else if let Some(parent) = row.parent.filter(|_| collapse) {
                    marking.end_run();
                    select(parent);
                } else if matches(&keys.activate, code, modifiers) {
                    on_activate.call(row.id.clone());
                } else if !keys.mark_key(code, modifiers).is_some_and(|key| {
                    marking.key(key, Some(row.id.clone()), || {
                        rows.iter().map(|row| row.id.clone()).collect()
                    })
                }) {
                    return;
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            { content }
        }
    }
}

/// A node as a row: where it sits and whether it shows children.
#[derive(Debug, Clone, PartialEq, Default)]
struct Row {
    id: String,
    label: String,
    tone: LabelTone,
    detail: String,
    label_spans: Vec<Span>,
    detail_spans: Vec<Span>,
    mark: TreeMark,
    depth: usize,
    /// The row of the node's parent.
    parent: Option<usize>,
    /// Has children, or is expandable, so it can expand.
    branch: bool,
    open: bool,
    /// Open with no children, waiting for them.
    empty: bool,
}

impl Row {
    fn loading(&self) -> bool {
        self.open && self.empty
    }

    fn label_content(&self) -> Vec<Span> {
        if self.label_spans.is_empty() {
            vec![Span::plain(&self.label)]
        } else {
            self.label_spans.clone()
        }
    }

    fn has_detail(&self) -> bool {
        !self.detail.is_empty() || !self.detail_spans.is_empty()
    }

    /// The detail and the gap before it.
    fn detail_content(&self) -> Vec<Span> {
        let mut spans = vec![Span::plain("  ")];
        if self.detail_spans.is_empty() {
            spans.push(Span::plain(&self.detail));
        } else {
            spans.extend_from_slice(&self.detail_spans);
        }
        spans
    }

    fn marker(&self) -> &'static str {
        match (self.branch, self.open) {
            (false, _) => "  ",
            (true, false) => "▸ ",
            (true, true) => "▾ ",
        }
    }
}

/// The rows shown: every root, and the children of every expanded node shown, depth first.
fn flatten(nodes: &[TreeNode], expanded: &HashSet<String>) -> Vec<Row> {
    fn walk(
        nodes: &[TreeNode],
        depth: usize,
        parent: Option<usize>,
        expanded: &HashSet<String>,
        rows: &mut Vec<Row>,
    ) {
        for node in nodes {
            let index = rows.len();
            let branch = node.expandable || !node.children.is_empty();
            let open = branch && expanded.contains(&node.id);
            rows.push(Row {
                id: node.id.clone(),
                label: node.label.clone(),
                tone: node.tone,
                detail: node.detail.clone(),
                label_spans: node.label_spans.clone(),
                detail_spans: node.detail_spans.clone(),
                mark: node.mark.clone(),
                depth,
                parent,
                branch,
                open,
                empty: node.children.is_empty(),
            });
            if open {
                walk(&node.children, depth + 1, Some(index), expanded, rows);
            }
        }
    }
    let mut rows = Vec::new();
    walk(nodes, 0, None, expanded, &mut rows);
    rows
}

fn spaced(mut spans: Vec<Span>) -> Vec<Span> {
    spans.push(Span::new(" ", SpanStyle::default()));
    spans
}

fn spinner_gap() -> Style {
    let mut style = Style::new();
    style.padding(EdgeInsets {
        right: 1,
        ..EdgeInsets::default()
    });
    style
}

fn marker() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
