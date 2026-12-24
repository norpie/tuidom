use std::collections::HashSet;
use std::path::PathBuf;

use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{NodeRef, Signal, View, node_ref, state, view, virtual_list, virtual_list_ref};

use crate::button::Button;
use crate::calendar::Calendar;
use crate::checkbox::Checkbox;
use crate::code_view::CodeView;
use crate::combobox::Combobox;
use crate::date::Date;
use crate::date_picker::DatePicker;
use crate::drawer::Drawer;
use crate::file_picker::FilePicker;
use crate::list::List;
use crate::log_view::LogView;
use crate::markdown_view::MarkdownView;
use crate::modal::Modal;
use crate::number_input::NumberInput;
use crate::pagination::Pagination;
use crate::popover::{Popover, PopoverPlacement};
use crate::radio_group::RadioGroup;
use crate::roving::ITEM;
use crate::scrollable::Scrollable;
use crate::segmented_control::SegmentedControl;
use crate::select::Select;
use crate::slider::Slider;
use crate::switch::Switch;
use crate::table::{Column, Table};
use crate::tabs::Tabs;
use crate::text_area::TextArea;
use crate::text_input::TextInput;
use crate::theme::{Theme, install_theme};
use crate::tree::{Tree, TreeNode};

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

fn focused(h: &Harness) -> Option<NodeId> {
    h.document().focused()
}

/// A focusable opener and a modal of two fields, the second with `autofocus`.
fn second_field_in_a_modal(open: Signal<bool>, first: NodeRef, second: NodeRef) -> View {
    let (a, b) = (state(String::new()), state(String::new()));
    view! {
        box {
            style: column(),
            box { "test_id": "opener", focusable: true, text("opener") },
            Modal {
                open: open,
                TextInput { value: a, focus_ref: first },
                TextInput { value: b, focus_ref: second, autofocus: true },
            },
        }
    }
}

/// A component with one focusable node, mounted with `focus_ref`, `autofocus` and `disabled`.
struct Case {
    name: &'static str,
    can_disable: bool,
    mount: fn(NodeRef, bool, bool) -> View,
}

const CASES: &[Case] = &[
    Case {
        name: "TextInput",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let value = state(String::new());
            view! { TextInput { value: value, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "TextArea",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let value = state(String::new());
            view! { TextArea { value: value, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "NumberInput",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let value = state(0.0);
            view! { NumberInput { value: value, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Button",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            view! { Button { label: "Go", focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Checkbox",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let checked = state(false);
            view! { Checkbox { checked: checked, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Switch",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let checked = state(false);
            view! { Switch { checked: checked, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Slider",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let value = state(0.0);
            view! { Slider { value: value, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Select",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let selected = state(None);
            view! { Select { options: vec![String::from("a")], selected: selected, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Combobox",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let selected = state(None);
            view! { Combobox { options: vec![String::from("a")], selected: selected, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "DatePicker",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let value = state(None);
            view! { DatePicker { value: value, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Calendar",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let day = state(Date::default());
            view! { Calendar { selected: day, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "Pagination",
        can_disable: true,
        mount: |focus_ref, autofocus, disabled| {
            let page = state(0);
            view! { Pagination { pages: 3, page: page, focus_ref: focus_ref, autofocus: autofocus, disabled: disabled } }
        },
    },
    Case {
        name: "List",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            let selected = state(0);
            view! { List { count: 3, render: |i: usize| view! { text(i.to_string()) }, selected: selected, focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "Table",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            let selected = state(0);
            view! { Table { columns: vec![Column::new("A", 5)], count: 3, selected: selected, focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "Tree",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            let expanded = state(HashSet::new());
            let selected = state(None);
            view! { Tree { nodes: vec![TreeNode::new("a", "a")], expanded: expanded, selected: selected, focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "FilePicker",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            view! { FilePicker { root: PathBuf::from("."), on_pick: |_| {}, focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "LogView",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            view! { LogView { count: 3, line: |i: usize| i.to_string(), focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "CodeView",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            view! { CodeView { count: 3, line: |_| Vec::new(), focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "MarkdownView",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            view! { MarkdownView { source: "text", focus_ref: focus_ref, autofocus: autofocus, style: tall() } }
        },
    },
    Case {
        name: "Scrollable",
        can_disable: false,
        mount: |focus_ref, autofocus, _| {
            view! { Scrollable { focus_ref: focus_ref, autofocus: autofocus, style: tall(), text("row") } }
        },
    },
];

/// A control whose items take focus one by one, over `count` options with the second selected.
type Roving = fn(usize, bool, bool) -> View;

fn options(count: usize) -> Vec<String> {
    ["one", "two", "three"][..count]
        .iter()
        .map(|option| option.to_string())
        .collect()
}

const ROVING: &[(&str, Roving)] = &[
    ("RadioGroup", |count, autofocus, disabled| {
        let selected = state(1);
        view! { RadioGroup { options: options(count), selected: selected, autofocus: autofocus, disabled: disabled } }
    }),
    ("SegmentedControl", |count, autofocus, disabled| {
        let selected = state(1);
        view! { SegmentedControl { options: options(count), selected: selected, autofocus: autofocus, disabled: disabled } }
    }),
    ("Tabs", |count, autofocus, disabled| {
        let selected = state(1);
        view! { Tabs { tabs: options(count), selected: selected, autofocus: autofocus, disabled: disabled, text("pane") } }
    }),
];

#[test]
fn autofocus_on_a_roving_control_lands_on_the_selected_item() {
    for &(name, mount) in ROVING {
        let focused_item = |count, autofocus, disabled| {
            let mut h = Harness::new(40, 6, move || {
                install_theme(Theme::dark());
                mount(count, autofocus, disabled)
            });
            h.screen();
            focused(&h).and_then(|node| h.document().attr(node, ITEM).unwrap())
        };
        assert_eq!(focused_item(3, true, false).as_deref(), Some("1"), "{name}");
        assert_eq!(focused_item(1, true, false).as_deref(), Some("0"), "{name}");
        assert_eq!(focused_item(0, true, false), None, "{name}");
        assert_eq!(focused_item(3, true, true), None, "{name}");
        assert_eq!(focused_item(3, false, false), None, "{name}");
    }
}

#[test]
fn an_outer_components_autofocus_wins_over_one_inside_it() {
    let (area, field) = (node_ref(), node_ref());
    let mut h = Harness::new(40, 8, move || {
        install_theme(Theme::dark());
        let value = state(String::new());
        view! {
            Scrollable {
                focus_ref: area,
                autofocus: true,
                style: tall(),
                TextInput { value: value, focus_ref: field, autofocus: true },
            }
        }
    });
    h.screen();
    assert!(field.node().is_some());
    assert_eq!(focused(&h), area.node());
}

fn tall() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(10));
    style
}

#[test]
fn a_pagination_of_no_pages_is_passed_over() {
    let field = node_ref();
    let mut h = Harness::new(40, 6, move || {
        install_theme(Theme::dark());
        let page = state(0);
        view! { Pagination { pages: 0, page: page, focus_ref: field, autofocus: true } }
    });
    h.screen();
    assert_eq!(focused(&h), None);
}

fn mounted(case: &'static Case, autofocus: bool, disabled: bool) -> (Harness, NodeRef) {
    let field = node_ref();
    let mut h = Harness::new(60, 20, move || {
        install_theme(Theme::dark());
        (case.mount)(field, autofocus, disabled)
    });
    h.screen();
    (h, field)
}

#[test]
fn focus_ref_is_bound_to_the_focusable_node() {
    for case in CASES {
        let (mut h, field) = mounted(case, false, false);
        let node = field.node();
        assert!(node.is_some(), "{}", case.name);
        assert_eq!(focused(&h), None, "{}", case.name);
        field.focus();
        h.screen();
        assert_eq!(focused(&h), node, "{}", case.name);
    }
}

#[test]
fn autofocus_focuses_on_mount_unless_disabled() {
    for case in CASES {
        let (h, field) = mounted(case, true, false);
        assert!(field.node().is_some(), "{}", case.name);
        assert_eq!(focused(&h), field.node(), "{}", case.name);
        if case.can_disable {
            let (h, _) = mounted(case, true, true);
            assert_eq!(focused(&h), None, "{}", case.name);
        }
    }
}

#[test]
fn a_write_to_autofocus_after_mounting_does_nothing() {
    let autofocus = state(false);
    let field = node_ref();
    let mut h = Harness::new(40, 6, move || {
        install_theme(Theme::dark());
        let value = state(String::new());
        view! { TextInput { value: value, focus_ref: field, autofocus: autofocus.get() } }
    });
    autofocus.set(true);
    h.screen();
    assert!(field.node().is_some());
    assert_eq!(focused(&h), None);
}

#[test]
fn autofocus_takes_focus_in_an_if_branch_mounted_later() {
    let shown = state(false);
    let (first, second) = (node_ref(), node_ref());
    let mut h = Harness::new(40, 8, move || {
        install_theme(Theme::dark());
        let (a, b) = (state(String::new()), state(String::new()));
        view! {
            box {
                style: column(),
                TextInput { value: a, focus_ref: first, autofocus: true },
                if shown.get() {
                    TextInput { value: b, focus_ref: second, autofocus: true }
                },
            }
        }
    });
    h.screen();
    assert_eq!(focused(&h), first.node());
    shown.set(true);
    h.screen();
    assert_eq!(focused(&h), second.node());
}

#[test]
fn a_virtual_list_row_takes_focus_again_each_time_it_is_mounted() {
    let (row, other) = (node_ref(), node_ref());
    let list = virtual_list_ref();
    let mut h = Harness::new(20, 6, move || {
        install_theme(Theme::dark());
        let mut short = Style::new();
        short.height(Length::Cells(4));
        view! {
            box {
                style: column(),
                Button { label: "other", focus_ref: other },
                {
                    virtual_list(
                        || 50,
                        move |i| {
                            if i == 0 {
                                view! { Button { label: "first", focus_ref: row, autofocus: true } }
                            } else {
                                view! { text(format!("row {i}")) }
                            }
                        },
                    )
                    .style(short.clone())
                    .list_ref(list)
                },
            }
        }
    });
    h.screen();
    assert_eq!(focused(&h), row.node());

    other.focus();
    h.screen();
    list.scroll_into_view(40);
    h.screen();
    assert_eq!(row.node(), None, "the row is still mounted");
    assert_eq!(focused(&h), other.node());

    list.scroll_into_view(0);
    h.screen();
    assert!(row.node().is_some());
    assert_eq!(focused(&h), row.node());
}

#[test]
fn of_two_mounted_together_the_last_wins() {
    let (first, second) = (node_ref(), node_ref());
    let mut h = Harness::new(40, 8, move || {
        install_theme(Theme::dark());
        let (a, b) = (state(String::new()), state(String::new()));
        view! {
            box {
                style: column(),
                TextInput { value: a, focus_ref: first, autofocus: true },
                TextInput { value: b, focus_ref: second, autofocus: true },
            }
        }
    });
    h.screen();
    assert_eq!(focused(&h), second.node());
}

/// An opener, and a drawer or trapping popover of two fields, the second with `autofocus`.
fn second_field_in_a_surface(
    drawer: bool,
    open: Signal<bool>,
    first: NodeRef,
    second: NodeRef,
) -> View {
    let (a, b) = (state(String::new()), state(String::new()));
    let fields = move || {
        view! {
            box {
                style: column(),
                TextInput { value: a, focus_ref: first },
                TextInput { value: b, focus_ref: second, autofocus: true },
            }
        }
    };
    view! {
        box {
            style: column(),
            box { "test_id": "opener", focusable: true, text("opener") },
            if drawer {
                Drawer { open: open, { fields() } }
            },
            if !drawer && open.get() {
                Popover {
                    placement: PopoverPlacement::Cell { x: 0, y: 2 },
                    on_dismiss: move |_| open.set(false),
                    { fields() },
                }
            },
        }
    }
}

#[test]
fn autofocus_wins_in_a_drawer_and_a_trapping_popover() {
    for drawer in [true, false] {
        let (first, second) = (node_ref(), node_ref());
        let mut h = Harness::new(60, 16, move || {
            install_theme(Theme::dark());
            second_field_in_a_surface(drawer, state(true), first, second)
        });
        h.screen();
        assert_eq!(focused(&h), second.node(), "drawer: {drawer}");

        let open = state(false);
        let (first, second) = (node_ref(), node_ref());
        let mut h = Harness::new(60, 16, move || {
            install_theme(Theme::dark());
            second_field_in_a_surface(drawer, open, first, second)
        });
        h.press(KeyCode::Tab);
        let opener = h.find_attr("test_id", "opener");
        assert_eq!(focused(&h), opener, "drawer: {drawer}");
        open.set(true);
        h.screen();
        assert_eq!(focused(&h), second.node(), "drawer: {drawer}");
        h.press(KeyCode::Esc);
        h.screen();
        assert_eq!(focused(&h), opener, "drawer: {drawer}");
    }
}

#[test]
fn autofocus_wins_over_the_trap_of_a_modal_open_from_the_start() {
    let (first, second) = (node_ref(), node_ref());
    let mut h = Harness::new(40, 12, move || {
        install_theme(Theme::dark());
        second_field_in_a_modal(state(true), first, second)
    });
    h.screen();
    assert!(second.node().is_some());
    assert_eq!(focused(&h), second.node());
    assert_eq!(h.document().focus_context_depth(), 2);
}

#[test]
fn autofocus_wins_in_a_modal_opened_later_and_the_opener_gets_focus_back() {
    let open = state(false);
    let (first, second) = (node_ref(), node_ref());
    let mut h = Harness::new(40, 12, move || {
        install_theme(Theme::dark());
        second_field_in_a_modal(open, first, second)
    });
    h.press(KeyCode::Tab);
    let opener = h.find_attr("test_id", "opener");
    assert_eq!(focused(&h), opener);

    open.set(true);
    h.screen();
    assert_eq!(focused(&h), second.node());

    h.press(KeyCode::Esc);
    h.screen();
    assert_eq!(focused(&h), opener);
}
