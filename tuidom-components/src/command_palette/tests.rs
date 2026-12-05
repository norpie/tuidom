use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::shown;
use crate::theme::{Theme, install_theme};

fn commands() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Open file").hint("Ctrl+O"),
        MenuItem::new("Save").hint("Ctrl+S"),
        MenuItem::new("Save as").disabled(),
        MenuItem::new("Close").separated(),
        MenuItem::new("Quit").hint("Ctrl+Q"),
    ]
}

/// A focusable opener and the palette, which starts closed.
fn harness(open: Signal<bool>, picks: Signal<Vec<usize>>) -> Harness {
    Harness::new(80, 24, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        view! {
            box {
                style: column.clone(),
                box { test_id: "opener", focusable: true, text("opener") },
                CommandPalette {
                    open: open,
                    commands: commands(),
                    placeholder: "Type a command".to_string(),
                    on_select: move |i| picks.update(|all| all.push(i)),
                },
            }
        }
    })
}

/// The harness with the opener focused and the palette then opened.
fn opened(picks: Signal<Vec<usize>>) -> (Harness, Signal<bool>, NodeId) {
    let open = state(false);
    let mut h = harness(open, picks);
    let opener = h.find_attr("test_id", "opener").unwrap();
    h.focus(opener);
    open.set(true);
    (h, open, opener)
}

/// The modal's panel: the first child of the backdrop, the root's last child.
fn panel(h: &mut Harness) -> Option<NodeId> {
    let _ = h.screen();
    let doc = h.document();
    let last = *doc.get_node(doc.root()).unwrap().children.last().unwrap();
    let card = doc.get_node(last).unwrap().children.first().copied()?;
    doc.resolved_style(card)
        .unwrap()
        .stacking_context
        .then_some(card)
}

fn query(h: &mut Harness) -> String {
    let _ = h.screen();
    let focused = h.document().focused().unwrap();
    h.document().input_value(focused).unwrap()
}

#[test]
fn a_closed_palette_draws_nothing() {
    let mut h = harness(state(false), state(Vec::new()));
    assert!(panel(&mut h).is_none());
    assert!(h.find_text("Open file").is_none());
}

#[test]
fn opening_it_lists_the_commands_with_hints_and_focuses_the_input() {
    let (mut h, _, _) = opened(state(Vec::new()));
    assert!(panel(&mut h).is_some());
    assert!(h.find_text("Type a command").is_some());
    let (_, open_y) = h.find_text("Open file").unwrap();
    let (hint_x, hint_y) = h.find_text("Ctrl+O").unwrap();
    let (quit_x, _) = h.find_text("Ctrl+Q").unwrap();
    assert_eq!(hint_y, open_y);
    assert_eq!(hint_x, quit_x);
    assert_eq!(query(&mut h), "");
}

#[test]
fn enter_picks_a_filtered_command_by_its_index_and_closes() {
    let picks = state(Vec::new());
    let (mut h, open, opener) = opened(picks);
    h.type_text("qu");
    assert!(h.find_text("Open file").is_none());
    h.press(KeyCode::Enter);
    assert_eq!(picks.get(), vec![4]);
    assert!(!open.get());
    assert!(panel(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(opener));
}

#[test]
fn escape_and_a_press_outside_close_without_a_pick() {
    let picks = state(Vec::new());
    let (mut h, open, opener) = opened(picks);
    h.press(KeyCode::Esc);
    assert!(!open.get());
    assert_eq!(h.document().focused(), Some(opener));

    open.set(true);
    h.click(0, 23);
    assert!(!open.get());
    assert!(picks.get().is_empty());
}

#[test]
fn a_disabled_command_cannot_be_picked() {
    let picks = state(Vec::new());
    let (mut h, open, _) = opened(picks);
    h.type_text("save as");
    h.press(KeyCode::Enter);
    h.click_text("Save as");
    assert!(open.get());
    assert!(picks.get().is_empty());
}

#[test]
fn the_palette_keeps_its_size_as_matches_narrow() {
    let (mut h, _, _) = opened(state(Vec::new()));
    let card = panel(&mut h).unwrap();
    let before = h.document().screen_rect(card).unwrap();
    let (_, input_y) = h.find_text("Type a command").unwrap();

    h.type_text("quit");
    let after = h.document().screen_rect(card).unwrap();
    assert_eq!(after, before);
    let (_, quit_y) = h.find_text("Quit").unwrap();
    assert_eq!(quit_y, input_y + 2);
}

#[test]
fn reopening_starts_with_an_empty_query() {
    let (mut h, open, _) = opened(state(Vec::new()));
    h.type_text("sa");
    h.press(KeyCode::Esc);
    open.set(true);
    assert_eq!(query(&mut h), "");
    assert!(h.find_text("Open file").is_some());
}

#[test]
fn the_highlighted_row_draws_the_bar_in_the_left_padding_and_the_text_does_not_move() {
    let theme = Theme::dark();
    let (mut h, _, _) = opened(state(Vec::new()));
    let (x, y) = h.find_text("Open file").unwrap();
    let (save_x, save_y) = h.find_text("Save").unwrap();
    assert_eq!(x, save_x);
    let bar = h.cell(x - 1, y).unwrap();
    assert_eq!(bar.text, "\u{258E}");
    assert_eq!(bar.fg, Some(shown(&theme, "--primary")));
    assert_eq!(bar.bg, Some(shown(&theme, "--accent")));
    assert_eq!(h.cell(x - 1, save_y).unwrap().text.trim(), "");

    h.press(KeyCode::Down);
    assert_eq!(h.find_text("Open file"), Some((x, y)));
    assert_eq!(h.cell(x - 1, y).unwrap().text.trim(), "");
    assert_eq!(h.cell(x - 1, save_y).unwrap().text, "\u{258E}");
}
