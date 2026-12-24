use std::collections::HashSet;
use std::time::Duration;

use tuidom::NodeId;
use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::headless::ScreenColor;
use tuidom::style::{Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::shown;
use crate::theme::{FocusMark, RowHighlight, Shape, Theme, install_theme};

fn nodes() -> Vec<TreeNode> {
    vec![
        TreeNode::new("src", "src").with_children(vec![
            TreeNode::new("main", "main.rs"),
            TreeNode::new("view", "view").with_children(vec![TreeNode::new("mod", "mod.rs")]),
        ]),
        TreeNode::new("cargo", "Cargo.toml"),
    ]
}

struct Fixture {
    h: Harness,
    expanded: Signal<HashSet<String>>,
    selected: Signal<Option<String>>,
    activated: Signal<Vec<String>>,
}

/// The tree with `src` expanded and `src` selected, focused, on a screen it fits.
fn fixture() -> Fixture {
    keyed(None)
}

/// [`fixture`], with `keys` for the tree's keys.
fn keyed(keys: Option<ListKeys>) -> Fixture {
    let expanded = state(HashSet::from(["src".to_string()]));
    let selected = state(Some("src".to_string()));
    let activated = state(Vec::new());
    let mut h = Harness::new(16, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(16));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Tree {
                    nodes: nodes(),
                    expanded: expanded,
                    selected: selected,
                    on_activate: move |id| activated.update(|a| a.push(id)),
                    keys: keys.clone(),
                    style: style.clone(),
                },
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    Fixture {
        h,
        expanded,
        selected,
        activated,
    }
}

fn tree(h: &mut Harness) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    h.document().children(host)[0]
}

/// The tree's rows, without the scrollbar column.
fn rows(h: &mut Harness) -> Vec<String> {
    (0..6)
        .map(|y| {
            let row: String = h.row(y).chars().take(15).collect();
            row.trim_end().to_string()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn selected(f: &Fixture) -> Option<String> {
    f.selected.get()
}

#[test]
fn expanded_nodes_show_their_children_indented() {
    let mut f = fixture();
    assert_eq!(
        rows(&mut f.h),
        ["▾ src", "    main.rs", "  ▸ view", "  Cargo.toml"]
    );
}

#[test]
fn up_and_down_move_the_selection_over_the_rows_shown() {
    let mut f = fixture();
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Down);
    assert_eq!(selected(&f).as_deref(), Some("view"));
    f.h.press(KeyCode::End);
    assert_eq!(selected(&f).as_deref(), Some("cargo"));
    f.h.press(KeyCode::Up);
    assert_eq!(selected(&f).as_deref(), Some("view"));
}

#[test]
fn right_expands_then_enters_and_left_leaves_then_collapses() {
    let mut f = fixture();
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Right);
    assert!(f.expanded.get().contains("view"));
    assert_eq!(selected(&f).as_deref(), Some("view"));
    assert_eq!(rows(&mut f.h)[3], "      mod.rs");

    f.h.press(KeyCode::Right);
    assert_eq!(selected(&f).as_deref(), Some("mod"));

    f.h.press(KeyCode::Left);
    assert_eq!(selected(&f).as_deref(), Some("view"));
    f.h.press(KeyCode::Left);
    assert!(!f.expanded.get().contains("view"));
    f.h.press(KeyCode::Left);
    assert_eq!(selected(&f).as_deref(), Some("src"));
    f.h.press(KeyCode::Left);
    assert!(f.expanded.get().is_empty());
    assert_eq!(rows(&mut f.h), ["▸ src", "  Cargo.toml"]);
}

#[test]
fn the_selection_stays_on_its_node_as_rows_above_it_close() {
    let mut f = fixture();
    f.h.press(KeyCode::End);
    f.expanded.update(|open| open.clear());
    assert_eq!(rows(&mut f.h), ["▸ src", "  Cargo.toml"]);
    let (x, y) = f.h.find_text("Cargo.toml").unwrap();
    let doc = f.h.document();
    let row = doc
        .node(doc.node_at(x, y).unwrap())
        .unwrap()
        .parent
        .unwrap();
    assert!(doc.resolved_style(row).unwrap().background.is_some());

    f.h.press(KeyCode::Up);
    assert_eq!(selected(&f).as_deref(), Some("src"));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.activated.get(), ["src"]);
}

#[test]
fn a_click_on_a_label_selects_without_toggling() {
    let mut f = fixture();
    f.h.click_text("view");
    assert_eq!(selected(&f).as_deref(), Some("view"));
    assert!(!f.expanded.get().contains("view"));
    f.h.click_text("▸");
    assert!(f.expanded.get().contains("view"));
}

#[test]
fn a_right_press_selects_without_toggling_or_activating() {
    let mut f = fixture();
    let (x, y) = f.h.find_text("view").unwrap();
    f.h.right_click(x, y);
    assert_eq!(selected(&f).as_deref(), Some("view"));
    assert_eq!(f.h.document().focused(), Some(tree(&mut f.h)));
    assert!(!f.expanded.get().contains("view"));
    assert!(f.activated.get().is_empty());
}

#[test]
fn growing_in_a_bounded_column_stays_inside_it() {
    let mut h = Harness::new(16, 8, move || {
        install_theme(filled());
        let mut host = Style::new();
        host.flex_direction(tuidom::style::FlexDirection::Column);
        host.width(Length::Percent(100.0));
        host.height(Length::Cells(4));
        let mut grow = Style::new();
        grow.flex_grow(1.0);
        let many = (0..50)
            .map(|i| TreeNode::new(format!("{i}"), format!("node {i}")))
            .collect::<Vec<_>>();
        view! {
            box {
                style: host.clone(),
                Tree {
                    nodes: many.clone(),
                    expanded: state(HashSet::new()),
                    selected: state(None),
                    style: grow.clone(),
                },
            }
        }
    });
    assert!(h.row(3).contains("node 3"), "{:?}", h.row(3));
    assert_eq!(h.row(4), "");
}

/// The tree with `src` expanded, its nodes marked into `marked`, focused on `at`.
fn marking(at: &str, marked: Signal<HashSet<String>>) -> Fixture {
    let expanded = state(HashSet::from(["src".to_string()]));
    let selected = state(Some(at.to_string()));
    let mut h = Harness::new(16, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(16));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Tree {
                    nodes: nodes(),
                    expanded: expanded,
                    selected: selected,
                    marked: Some(marked),
                    style: style.clone(),
                },
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    Fixture {
        h,
        expanded,
        selected,
        activated: state(Vec::new()),
    }
}

fn ids(items: &[&str]) -> HashSet<String> {
    items.iter().map(|id| id.to_string()).collect()
}

#[test]
fn nodes_are_marked_by_id_in_a_column_before_the_indentation() {
    let marked = state(HashSet::new());
    let mut f = marking("src", marked);
    f.h.press(KeyCode::Char(' '));
    assert_eq!(marked.get(), ids(&["src"]));
    assert_eq!(
        rows(&mut f.h),
        ["✓ ▾ src", "      main.rs", "    ▸ view", "    Cargo.toml"]
    );
}

#[test]
fn a_mark_under_a_collapsed_node_stays_and_ctrl_a_keeps_it() {
    let marked = state(HashSet::new());
    let mut f = marking("main", marked);
    f.h.press(KeyCode::Char(' '));
    f.h.press(KeyCode::Up);
    f.h.press(KeyCode::Left);
    assert!(!f.expanded.get().contains("src"));
    assert_eq!(marked.get(), ids(&["main"]));
    f.h.press_with(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(marked.get(), ids(&["main", "src", "cargo"]));
}

#[test]
fn expanding_ends_a_shift_run_so_it_counts_the_new_rows() {
    let marked = state(HashSet::new());
    let mut f = marking("cargo", marked);
    f.h.press_with(KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), ids(&["cargo", "view"]));
    f.h.press(KeyCode::Right);
    assert!(f.expanded.get().contains("view"));
    f.h.press_with(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(selected(&f).as_deref(), Some("mod"));
    assert_eq!(marked.get(), ids(&["cargo", "view", "mod"]));
}

#[test]
fn a_ctrl_click_marks_the_node_it_lands_on() {
    let marked = state(HashSet::new());
    let mut f = marking("src", marked);
    let (x, y) = f.h.find_text("Cargo.toml").unwrap();
    f.h.click_with(x, y, KeyModifiers::CONTROL);
    assert_eq!(marked.get(), ids(&["cargo"]));
    assert_eq!(selected(&f).as_deref(), Some("cargo"));
}

struct Lazy {
    h: Harness,
    nodes: Signal<Vec<TreeNode>>,
    expands: Signal<Vec<String>>,
}

/// An expandable `dir` with no children yet, recording each `on_expand`, selected and focused.
fn lazy(load: bool) -> Lazy {
    let nodes = state(vec![
        TreeNode::new("dir", "dir").expandable(true),
        TreeNode::new("file", "file"),
    ]);
    let expanded = state(HashSet::new());
    let selected = state(Some("dir".to_string()));
    let expands = state(Vec::new());
    let mut h = Harness::new(20, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(20));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Tree {
                    nodes: nodes.get(),
                    expanded: expanded,
                    selected: selected,
                    on_expand: move |id: String| {
                        expands.update(|e| e.push(id.clone()));
                        if load {
                            nodes.update(|nodes| {
                                nodes[0].children = vec![TreeNode::new("child", "child")];
                            });
                        }
                    },
                    style: style.clone(),
                },
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    Lazy { h, nodes, expands }
}

#[test]
fn an_expandable_node_without_children_can_expand() {
    let mut f = lazy(true);
    assert_eq!(f.h.row(0), "▸ dir");

    f.h.press(KeyCode::Right);
    assert_eq!(f.expands.get(), vec!["dir".to_string()]);
    assert_eq!(f.h.row(0), "▾ dir");
    assert_eq!(f.h.row(1), "    child");
}

#[test]
fn an_open_node_waiting_for_children_says_so() {
    let mut f = lazy(false);
    f.h.press(KeyCode::Right);
    assert_eq!(f.h.row(0), "▾ dir  loading…");
    assert_eq!(f.h.row(1), "  file");

    // Known to be empty, it stops being expandable and shows as a leaf.
    f.nodes.update(|nodes| nodes[0].expandable = false);
    assert_eq!(f.h.row(0), "  dir");
}

#[test]
fn on_expand_is_called_on_expanding_only() {
    let mut f = lazy(true);
    let (x, y) = f.h.find_text("▸").unwrap();
    f.h.click(x, y);
    f.h.press(KeyCode::Left);
    f.h.press(KeyCode::Right);
    assert_eq!(f.expands.get(), vec!["dir".to_string(), "dir".to_string()]);
}

#[test]
fn rebound_keys_expand_and_collapse() {
    let plain = |c| vec![(KeyCode::Char(c), KeyModifiers::empty())];
    let mut f = keyed(Some(ListKeys {
        expand: plain('l'),
        collapse: plain('h'),
        ..ListKeys::default()
    }));
    f.h.press(KeyCode::Char('h'));
    assert!(f.expanded.get().is_empty());
    f.h.press(KeyCode::Left);
    f.h.press(KeyCode::Right);
    assert!(f.expanded.get().is_empty());
    f.h.press(KeyCode::Char('l'));
    assert!(f.expanded.get().contains("src"));
    f.h.press(KeyCode::Char('l'));
    assert_eq!(selected(&f).as_deref(), Some("main"));
}

#[test]
fn a_selection_the_app_writes_scrolls_into_view() {
    let selected = state(Some("n0".to_string()));
    let mut h = Harness::new(16, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(16));
        style.height(Length::Cells(6));
        let nodes: Vec<TreeNode> = (0..30)
            .map(|i| TreeNode::new(format!("n{i}"), format!("node {i}")))
            .collect();
        view! {
            box {
                "test_id": "host",
                Tree {
                    nodes: nodes.clone(),
                    expanded: state(HashSet::new()),
                    selected: selected,
                    style: style.clone(),
                },
            }
        }
    });
    selected.set(Some("n20".to_string()));
    assert_eq!(rows(&mut h)[5], "  node 20");
    selected.set(Some("n2".to_string()));
    assert_eq!(rows(&mut h)[0], "  node 2");
}

#[test]
fn selecting_a_node_added_in_the_same_batch_scrolls_to_it() {
    let flat = |n: usize| -> Vec<TreeNode> {
        (0..n)
            .map(|i| TreeNode::new(format!("n{i}"), format!("node {i}")))
            .collect()
    };
    let (nodes, selected) = (state(flat(20)), state(Some("n0".to_string())));
    let mut h = Harness::new(16, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(16));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Tree {
                    nodes: nodes.get(),
                    expanded: state(HashSet::new()),
                    selected: selected,
                    style: style.clone(),
                },
            }
        }
    });
    assert_eq!(rows(&mut h)[0], "  node 0");
    tuidom_ui::batch(|| {
        nodes.set(flat(21));
        selected.set(Some("n20".to_string()));
    });
    assert_eq!(rows(&mut h)[5], "  node 20");
}

#[test]
fn a_node_takes_its_tone_until_it_is_selected() {
    let selected = state(Some("a".to_string()));
    let mut h = Harness::new(16, 4, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(16));
        style.height(Length::Cells(4));
        view! {
            box {
                Tree {
                    nodes: vec![
                        TreeNode::new("a", "plain"),
                        TreeNode::new("b", "waiting").tone(LabelTone::Warning),
                    ],
                    expanded: state(HashSet::new()),
                    selected: selected,
                    style: style.clone(),
                },
            }
        }
    });
    let color = |h: &mut Harness, needle: &str| {
        let (x, y) = h.find_text(needle).unwrap();
        let doc = h.document();
        doc.resolved_style(doc.node_at(x, y).unwrap())
            .unwrap()
            .color
    };
    let dark = crate::theme::Palette::dark();
    let literal = crate::test_support::literal;
    assert_eq!(color(&mut h, "waiting"), literal(&dark.warning));
    selected.set(Some("b".to_string()));
    assert_eq!(color(&mut h, "waiting"), literal(&dark.muted_foreground));
    assert_eq!(color(&mut h, "plain"), literal(&dark.foreground));
}

/// The dark theme with the plain row fill and ring focus these tests were written against.
fn filled() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            row: RowHighlight::Fill,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

#[test]
fn a_nodes_detail_is_drawn_muted_after_its_label() {
    let expanded = state(HashSet::new());
    let selected = state(Some("a".to_string()));
    let mut h = Harness::new(24, 4, move || {
        install_theme(filled());
        view! {
            Tree {
                nodes: vec![
                    TreeNode::new("a", "alpha"),
                    TreeNode::new("b", "beta").detail("12 KB"),
                ],
                expanded: expanded,
                selected: selected,
            }
        }
    });
    let (x, y) = h.find_text("beta").unwrap();
    assert_eq!(h.row(y).trim_end(), "  beta  12 KB");
    let label = h.cell(x, y).unwrap();
    let detail = h.cell(x + 6, y).unwrap();
    assert_eq!(detail.text, "1");
    assert_ne!(label.fg, detail.fg);
}

/// The color of the first cell of `needle` on screen.
fn fg(h: &mut Harness, needle: &str) -> Option<ScreenColor> {
    let (x, y) = h.find_text(needle).unwrap();
    h.cell(x, y).unwrap().fg
}

#[test]
fn a_mark_is_drawn_before_the_label_in_its_own_color() {
    let selected = state(Some("a".to_string()));
    let mut h = Harness::new(24, 4, move || {
        install_theme(filled());
        view! {
            Tree {
                nodes: vec![
                    TreeNode::new("a", "plain"),
                    TreeNode::new("b", "agent").mark(TreeMark::text("●", LabelTone::Success)),
                    TreeNode::new("c", "ended")
                        .tone(LabelTone::Muted)
                        .mark(TreeMark::text("●", LabelTone::Destructive)),
                ],
                expanded: state(HashSet::new()),
                selected: selected,
            }
        }
    });
    let theme = filled();
    assert_eq!(h.row(0).trim_end(), "  plain");
    assert_eq!(h.row(1).trim_end(), "  ● agent");
    assert_eq!(h.row(2).trim_end(), "  ● ended");
    assert_eq!(fg(&mut h, "●"), Some(shown(&theme, "--success")));
    assert_eq!(fg(&mut h, "agent"), Some(shown(&theme, "--foreground")));
    assert_eq!(
        h.cell(2, 2).unwrap().fg,
        Some(shown(&theme, "--destructive"))
    );
    assert_eq!(
        fg(&mut h, "ended"),
        Some(shown(&theme, "--muted-foreground"))
    );

    selected.set(Some("b".to_string()));
    let (x, y) = h.find_text("●").unwrap();
    let dot = h.cell(x, y).unwrap();
    assert_eq!(dot.fg, Some(shown(&theme, "--success")));
    assert_eq!(dot.bg, Some(shown(&theme, "--muted")));
    assert_eq!(
        fg(&mut h, "agent"),
        Some(shown(&theme, "--muted-foreground"))
    );
}

#[test]
fn a_busy_nodes_spinner_turns_and_survives_new_nodes() {
    let busy = |label: &str| {
        vec![
            TreeNode::new("a", label),
            TreeNode::new("b", "agent").mark(TreeMark::Spinner(LabelTone::Accent)),
        ]
    };
    let nodes = state(busy("plain"));
    let mut h = Harness::new(24, 4, move || {
        install_theme(filled());
        view! {
            Tree {
                nodes: nodes.get(),
                expanded: state(HashSet::new()),
                selected: state(None),
            }
        }
    });
    assert_eq!(h.row(1).trim_end(), "  ⠋ agent");
    h.advance(Duration::from_millis(80));
    assert_eq!(h.row(1).trim_end(), "  ⠙ agent");

    nodes.set(busy("renamed"));
    assert_eq!(h.row(0).trim_end(), "  renamed");
    assert_eq!(h.row(1).trim_end(), "  ⠙ agent");
    h.advance(Duration::from_millis(80));
    assert_eq!(h.row(1).trim_end(), "  ⠹ agent");

    nodes.set(vec![TreeNode::new("b", "agent")]);
    assert_eq!(h.row(0).trim_end(), "  agent");
}

fn spanned(id: &str) -> TreeNode {
    let colored = |text: &str, var: &'static str| {
        Span::new(text, SpanStyle::default().color(Color::var(var)))
    };
    TreeNode::new(id, "unused")
        .tone(LabelTone::Warning)
        .detail("unused")
        .label_spans(vec![
            Span::new("aa", SpanStyle::default().bold()),
            colored("bb", "--success"),
        ])
        .detail_spans(vec![Span::plain("cc"), colored("dd", "--destructive")])
        .mark(TreeMark::Spinner(LabelTone::Accent))
}

#[test]
fn spans_keep_their_colors_and_the_rest_follow_the_row() {
    for row in [RowHighlight::Fill, RowHighlight::Bar] {
        let theme = Theme {
            shape: Shape {
                row,
                ..filled().shape
            },
            ..filled()
        };
        let installed = theme.clone();
        let selected = state(None::<String>);
        let mut h = Harness::new(24, 3, move || {
            install_theme(installed.clone());
            view! {
                box {
                    "test_id": "host",
                    Tree {
                        nodes: vec![spanned("a"), TreeNode::new("b", "other")],
                        expanded: state(HashSet::new()),
                        selected: selected,
                    },
                }
            }
        });
        let check = |h: &mut Harness, label: &'static str, case: &str| {
            let text = h.row(0).replace('┃', "");
            assert_eq!(text.trim(), "⠋ aabb  ccdd", "{case}");
            for (needle, var, bold) in [
                ("⠋", "--primary", false),
                ("aa", label, true),
                ("bb", "--success", false),
                ("cc", "--muted-foreground", false),
                ("dd", "--destructive", false),
            ] {
                let (x, y) = h.find_text(needle).unwrap();
                let cell = h.cell(x, y).unwrap();
                assert_eq!(cell.fg, Some(shown(&theme, var)), "{case} {needle}");
                assert_eq!(cell.bold, bold, "{case} {needle}");
            }
        };
        let filled_row = row == RowHighlight::Fill;

        check(&mut h, "--warning", "unselected, unfocused");
        selected.set(Some("a".to_string()));
        let text = if filled_row {
            "--muted-foreground"
        } else {
            "--foreground"
        };
        check(&mut h, text, "selected, unfocused");

        let tree = tree(&mut h);
        h.focus(tree);
        let text = if filled_row {
            "--accent-foreground"
        } else {
            "--foreground"
        };
        check(&mut h, text, "selected, focused");
        selected.set(Some("b".to_string()));
        check(&mut h, "--warning", "unselected, focused");
    }
}
