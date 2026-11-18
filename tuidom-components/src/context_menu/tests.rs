use tuidom::NodeId;
use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Cut"),
        MenuItem::new("Copy"),
        MenuItem::new("Paste"),
    ]
}

fn area() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.width(Length::Cells(16));
    style.height(Length::Cells(14));
    style
}

#[derive(Clone, Copy)]
struct Record {
    picks: Signal<Vec<usize>>,
    opened: Signal<Vec<NodeId>>,
}

/// Two context menus side by side: "alpha" with a focusable child and `items`, and "beta" with
/// one item of its own.
fn harness(items: Signal<Vec<MenuItem>>, record: Record) -> Harness {
    Harness::new(40, 16, move || {
        install_theme(Theme::dark());
        let mut row = Style::new();
        row.flex_direction(FlexDirection::Row);
        view! {
            box {
                style: row.clone(),
                ContextMenu {
                    items: items.get(),
                    on_select: move |i| record.picks.update(|all| all.push(i)),
                    on_open: move |node| record.opened.update(|all| all.push(node)),
                    style: area(),
                    text("alpha"),
                    box { test_id: "child", focusable: true, text("child") },
                },
                ContextMenu {
                    items: vec![MenuItem::new("Beta item")],
                    style: area(),
                    text("beta"),
                },
            }
        }
    })
}

fn record() -> Record {
    Record {
        picks: state(Vec::new()),
        opened: state(Vec::new()),
    }
}

/// The open list's surface: the last child of the root, where the portal put it.
fn surface(h: &mut Harness) -> Option<NodeId> {
    let doc = h.document();
    let last = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let style = doc.resolved_style(last).unwrap();
    style.stacking_context.then_some(last)
}

/// Where the open list's surface is drawn, if a list is open.
fn opened_at(h: &mut Harness) -> Option<(i32, i32)> {
    let _ = h.screen();
    let surface = surface(h)?;
    let rect = h.document().screen_rect(surface)?;
    Some((rect.x, rect.y))
}

#[test]
fn a_right_press_opens_the_list_at_the_pressed_cell() {
    let record = record();
    let mut h = harness(state(items()), record);
    h.click(2, 3);
    assert_eq!(opened_at(&mut h), None);

    h.right_click(2, 3);
    assert_eq!(opened_at(&mut h), Some((2, 3)));
    assert!(h.find_text("Copy").is_some());
    assert!(record.picks.get().is_empty());
}

#[test]
fn on_open_reports_the_pressed_node_and_no_items_open_nothing() {
    let record = record();
    let items = state(Vec::new());
    let mut h = harness(items, record);
    let (x, y) = h.find_text("child").unwrap();
    let child = h.find_attr("test_id", "child").unwrap();
    let pressed = h.document().get_node(child).unwrap().children[0];

    h.right_click(x, y);
    assert_eq!(record.opened.get(), vec![pressed]);
    assert_eq!(opened_at(&mut h), None);
}

#[test]
fn items_set_in_on_open_are_the_ones_shown() {
    let items = state(Vec::new());
    let mut h = Harness::new(40, 16, move || {
        install_theme(Theme::dark());
        view! {
            ContextMenu {
                items: items.get(),
                on_open: move |_| items.set(vec![MenuItem::new("Fresh")]),
                style: area(),
                text("alpha"),
            }
        }
    });
    h.right_click(0, 0);
    assert!(h.find_text("Fresh").is_some());
}

#[test]
fn choosing_an_item_closes_the_list_and_reports_its_index() {
    let record = record();
    let mut h = harness(state(items()), record);
    h.right_click(2, 3);
    h.press(KeyCode::Down);
    h.press(KeyCode::Enter);
    assert_eq!(record.picks.get(), vec![1]);
    assert_eq!(opened_at(&mut h), None);
}

#[test]
fn escape_and_a_left_press_outside_close_without_a_pick() {
    let record = record();
    let mut h = harness(state(items()), record);
    let child = h.find_attr("test_id", "child").unwrap();
    h.focus(child);

    h.right_click(2, 3);
    assert_ne!(h.document().focused(), Some(child));
    h.press(KeyCode::Esc);
    assert_eq!(opened_at(&mut h), None);
    assert_eq!(h.document().focused(), Some(child));

    h.right_click(2, 3);
    h.click_text("beta");
    assert_eq!(opened_at(&mut h), None);
    assert!(record.picks.get().is_empty());
    assert_eq!(h.document().focused(), Some(child));
}

#[test]
fn a_right_press_outside_the_list_reopens_it_where_it_lands() {
    let record = record();
    let mut h = harness(state(items()), record);
    h.right_click(2, 3);
    h.right_click(1, 10);
    assert_eq!(opened_at(&mut h), Some((1, 10)));
    assert_eq!(record.opened.get().len(), 2);

    let (x, y) = h.find_text("beta").unwrap();
    h.right_click(x, y);
    assert_eq!(opened_at(&mut h), Some((x, y)));
    assert!(h.find_text("Beta item").is_some());
    assert!(h.find_text("Copy").is_none());
}

#[test]
fn only_the_innermost_context_menu_opens() {
    let outer = state(Vec::new());
    let inner = state(Vec::new());
    let mut h = Harness::new(40, 16, move || {
        install_theme(Theme::dark());
        view! {
            ContextMenu {
                items: vec![MenuItem::new("Outer item")],
                on_open: move |node| outer.update(|all| all.push(node)),
                style: area(),
                text("outer"),
                ContextMenu {
                    items: vec![MenuItem::new("Inner item")],
                    on_open: move |node| inner.update(|all| all.push(node)),
                    text("inner"),
                },
            }
        }
    });
    let (x, y) = h.find_text("inner").unwrap();
    h.right_click(x, y);
    assert_eq!(inner.get().len(), 1);
    assert!(outer.get().is_empty());
    assert!(h.find_text("Inner item").is_some());
    assert!(h.find_text("Outer item").is_none());
}

#[test]
fn shift_f10_opens_the_list_below_the_focused_node() {
    let record = record();
    let mut h = harness(state(items()), record);
    let child = h.find_attr("test_id", "child").unwrap();
    h.focus(child);
    let rect = h.document().screen_rect(child).unwrap();

    h.press_with(KeyCode::F(10), KeyModifiers::SHIFT);
    assert_eq!(
        opened_at(&mut h),
        Some((rect.x, rect.y + i32::from(rect.height)))
    );
    assert_eq!(record.opened.get(), vec![child]);

    h.press(KeyCode::Esc);
    h.press(KeyCode::F(10));
    assert_eq!(opened_at(&mut h), None);
}

#[test]
fn a_right_press_on_selected_text_keeps_the_selection() {
    let record = record();
    let mut h = harness(state(items()), record);
    let (x, y) = h.find_text("alpha").unwrap();
    h.drag((x, y), &[(x + 4, y)]);
    let selection = h.document().selection();
    assert!(selection.is_some());

    h.right_click(x + 1, y);
    assert_eq!(opened_at(&mut h), Some((x + 1, y)));
    assert_eq!(h.document().selection(), selection);
}
