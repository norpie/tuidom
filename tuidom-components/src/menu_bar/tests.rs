use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::literal;
use crate::theme::{Palette, Theme, install_theme};

/// File, Edit, a disabled menu, an empty one, then Help.
fn menus() -> Vec<MenuBarMenu> {
    vec![
        MenuBarMenu::new(
            "File",
            vec![
                MenuItem::new("Open"),
                MenuItem::new("Export").disabled(),
                MenuItem::new("Save"),
            ],
        ),
        MenuBarMenu::new("Edit", vec![MenuItem::new("Undo"), MenuItem::new("Redo")]),
        MenuBarMenu::new("Gone", vec![MenuItem::new("Never")]).disabled(),
        MenuBarMenu::new("Empty", Vec::new()),
        MenuBarMenu::new("Help", vec![MenuItem::new("About")]),
    ]
}

/// The bar with a focusable box beside it and one below, recording each pick.
fn harness(picks: Signal<Vec<(usize, usize)>>) -> Harness {
    Harness::new(50, 12, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        view! {
            box {
                style: column.clone(),
                box {
                    MenuBar {
                        menus: menus(),
                        on_select: move |pick| picks.update(|p| p.push(pick)),
                    },
                    box { test_id: "beside", focusable: true, text("|") },
                },
                box { test_id: "below", focusable: true, text("below") },
            }
        }
    })
}

/// Each menu's trigger, in order.
fn triggers(h: &mut Harness) -> Vec<NodeId> {
    let doc = h.document();
    let mut node = doc.root();
    // root → column → row → bar
    for _ in 0..3 {
        node = doc.get_node(node).unwrap().children[0];
    }
    doc.get_node(node)
        .unwrap()
        .children
        .into_iter()
        .filter(|&child| doc.get_attr(child, "item").unwrap().is_some())
        .collect()
}

/// The open list: the last child of the root, where the portal put it.
fn list(h: &mut Harness) -> Option<NodeId> {
    let doc = h.document();
    let last = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let style = doc.resolved_style(last).unwrap();
    style.stacking_context.then_some(last)
}

/// Focus the trigger at `index` and open its menu.
fn open(h: &mut Harness, index: usize) {
    let trigger = triggers(h)[index];
    h.focus(trigger);
    h.press(KeyCode::Down);
}

fn showing(h: &mut Harness, label: &str) -> bool {
    h.find_text(label).is_some()
}

#[test]
fn the_bar_is_one_tab_stop_on_the_trigger_focused_last() {
    let mut h = harness(state(Vec::new()));
    let triggers = triggers(&mut h);
    assert_eq!(
        h.row(0).trim_end(),
        "  File    Edit    Gone    Empty    Help  |"
    );

    h.press(KeyCode::Tab);
    assert_eq!(h.document().focused(), Some(triggers[0]));
    h.press(KeyCode::Tab);
    assert_eq!(h.document().focused(), h.find_attr("test_id", "beside"));

    h.focus(triggers[1]);
    h.press(KeyCode::Tab);
    h.press(KeyCode::BackTab);
    assert_eq!(h.document().focused(), Some(triggers[1]));
}

#[test]
fn left_and_right_move_between_triggers_and_fall_through_at_the_ends() {
    let mut h = harness(state(Vec::new()));
    let triggers = triggers(&mut h);
    h.focus(triggers[1]);
    h.press(KeyCode::Right);
    assert_eq!(h.document().focused(), Some(triggers[3]));
    h.press(KeyCode::Right);
    assert_eq!(h.document().focused(), Some(triggers[4]));
    h.press(KeyCode::Right);
    assert_eq!(h.document().focused(), h.find_attr("test_id", "beside"));

    h.focus(triggers[3]);
    h.press(KeyCode::Left);
    assert_eq!(h.document().focused(), Some(triggers[1]));
    h.press(KeyCode::Left);
    h.press(KeyCode::Left);
    assert_eq!(h.document().focused(), Some(triggers[0]));
    assert!(list(&mut h).is_none());
}

#[test]
fn down_enter_and_space_open_a_menu_and_enter_on_an_item_reports_both_indexes() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    for key in [KeyCode::Down, KeyCode::Enter, KeyCode::Char(' ')] {
        let trigger = triggers(&mut h)[1];
        h.focus(trigger);
        h.press(key);
        assert!(showing(&mut h, "Undo"), "{key:?}");
        h.press(KeyCode::Esc);
    }

    open(&mut h, 0);
    h.press(KeyCode::Down);
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![(0, 2)]);
    assert!(list(&mut h).is_none());
}

#[test]
fn an_empty_menu_does_not_open() {
    let mut h = harness(state(Vec::new()));
    open(&mut h, 3);
    assert!(list(&mut h).is_none());
    h.click_text("Empty");
    assert!(list(&mut h).is_none());
}

#[test]
fn a_click_opens_a_menu() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    h.click_text("Help");
    assert!(showing(&mut h, "About"));
    h.click_text("About");
    assert_eq!(picks.get(), vec![(4, 0)]);
}

#[test]
fn left_and_right_while_open_switch_menus_wrap_and_skip_closed_ones() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    open(&mut h, 1);
    h.press(KeyCode::Right);
    assert!(showing(&mut h, "About"));
    assert!(!showing(&mut h, "Undo"));
    h.press(KeyCode::Right);
    assert!(showing(&mut h, "Open"));
    h.press(KeyCode::Left);
    assert!(showing(&mut h, "About"));

    // A switched-to menu highlights its first item.
    h.press(KeyCode::Left);
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![(1, 0)]);
}

#[test]
fn closing_focuses_the_trigger_of_the_menu_that_was_open() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    let triggers = triggers(&mut h);
    open(&mut h, 0);
    h.press(KeyCode::Right);
    h.press(KeyCode::Esc);
    assert!(list(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(triggers[1]));

    open(&mut h, 1);
    h.press(KeyCode::Right);
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![(4, 0)]);
    assert_eq!(h.document().focused(), Some(triggers[4]));
}

#[test]
fn a_disabled_menu_is_muted_and_takes_no_focus() {
    let mut h = harness(state(Vec::new()));
    let triggers = triggers(&mut h);
    let doc = h.document();
    let label = |trigger: NodeId| {
        let text = doc.get_node(trigger).unwrap().children[0];
        doc.resolved_style(text).unwrap().color
    };
    let dark = Palette::dark();
    assert_eq!(label(triggers[2]), literal(&dark.muted_foreground));
    assert_eq!(label(triggers[0]), literal(&dark.foreground));
    assert!(!doc.is_focusable(triggers[2]).unwrap());
}

#[test]
fn the_open_menus_trigger_is_drawn_in_the_accent() {
    let mut h = harness(state(Vec::new()));
    let triggers = triggers(&mut h);
    open(&mut h, 1);
    let doc = h.document();
    let dark = Palette::dark();
    assert_eq!(
        doc.resolved_style(triggers[1]).unwrap().background,
        Some(literal(&dark.accent))
    );
    let label = doc.get_node(triggers[1]).unwrap().children[0];
    assert_eq!(
        doc.resolved_style(label).unwrap().color,
        literal(&dark.accent_foreground)
    );
    assert_eq!(doc.resolved_style(triggers[0]).unwrap().background, None);
}

fn hover_text(h: &mut Harness, needle: &str) {
    let (x, y) = h.find_text(needle).unwrap();
    h.hover(x, y);
}

#[test]
fn hovering_another_trigger_while_open_switches_to_its_menu() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    open(&mut h, 0);
    hover_text(&mut h, "Edit");
    assert!(showing(&mut h, "Undo"));
    assert!(!showing(&mut h, "Open"));

    // The switched-to menu highlights its first item.
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![(1, 0)]);
}

#[test]
fn hovering_a_closed_menu_its_own_trigger_or_elsewhere_keeps_the_menu() {
    let mut h = harness(state(Vec::new()));
    open(&mut h, 1);
    for needle in ["Gone", "Empty", "Edit", "|", "below"] {
        hover_text(&mut h, needle);
        assert!(showing(&mut h, "Undo"), "{needle}");
    }
}

#[test]
fn pressing_another_trigger_while_open_switches_in_one_press() {
    let mut h = harness(state(Vec::new()));
    open(&mut h, 0);
    h.click_text("Help");
    assert!(showing(&mut h, "About"));
    assert!(!showing(&mut h, "Open"));
}

#[test]
fn pressing_the_open_trigger_or_elsewhere_closes_without_a_pick() {
    let picks = state(Vec::new());
    let mut h = harness(picks);
    let triggers = triggers(&mut h);
    open(&mut h, 1);
    h.click_text("Edit");
    assert!(list(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(triggers[1]));

    open(&mut h, 1);
    h.click_text("Gone");
    assert!(list(&mut h).is_none());

    open(&mut h, 1);
    h.click_text("below");
    assert!(list(&mut h).is_none());
    assert!(picks.get().is_empty());
}

#[test]
fn hovering_triggers_while_closed_only_moves_focus() {
    let mut h = harness(state(Vec::new()));
    let triggers = triggers(&mut h);
    hover_text(&mut h, "Help");
    assert_eq!(h.document().focused(), Some(triggers[4]));
    assert!(list(&mut h).is_none());
}

#[test]
fn a_bar_stretched_taller_keeps_its_triggers_one_row_and_opens_below_them() {
    let mut h = Harness::new(30, 8, || {
        install_theme(Theme::dark());
        let mut tall = Style::new();
        tall.height(Length::Cells(3));
        view! {
            box {
                MenuBar { menus: menus() },
                box { style: tall.clone(), text("|") },
            }
        }
    });
    let (x, y) = h.find_text("File").unwrap();
    let doc = h.document();
    let trigger = doc.get_parent(doc.node_at(x, y).unwrap()).unwrap();
    assert_eq!(doc.screen_rect(trigger).unwrap().height, 1);
    h.focus(trigger);
    h.press(KeyCode::Down);
    // The list's top padding row sits right under the trigger.
    assert_eq!(h.find_text("Open").map(|(_, y)| y), Some(2));
}

#[test]
fn a_trigger_is_as_wide_as_its_list_so_the_next_starts_past_it() {
    let mut h = Harness::new(40, 8, || {
        install_theme(Theme::dark());
        view! {
            box {
                MenuBar {
                    menus: vec![
                        MenuBarMenu::new("File", vec![MenuItem::new("Save everything")]),
                        MenuBarMenu::new("Edit", vec![MenuItem::new("Undo")]),
                    ],
                },
            }
        }
    });
    let (x, y) = h.find_text("File").unwrap();
    let doc = h.document().clone();
    let file = doc.get_parent(doc.node_at(x, y).unwrap()).unwrap();
    let file_rect = doc.screen_rect(file).unwrap();
    assert_eq!(file_rect.width, 17);
    assert_eq!(h.find_text("Edit").map(|(x, _)| x), Some(19));

    h.focus(file);
    h.press(KeyCode::Down);
    let list = doc.screen_rect(list(&mut h).unwrap()).unwrap();
    assert_eq!((list.x, list.width), (file_rect.x, file_rect.width));
}
