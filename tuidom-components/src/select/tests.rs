use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Color, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{cell, field_of, literal, shown};
use crate::theme::{
    FocusMark, Palette, RowHighlight, Shape, Surface, Theme, ThemeScope, install_theme,
};

fn sizes() -> Vec<String> {
    ["Small", "Medium", "Large"].map(String::from).to_vec()
}

fn harness(selected: Signal<Option<usize>>, clicks: Signal<u32>) -> Harness {
    harness_in(ringed(), selected, clicks)
}

/// The select at its own width, with a clickable label beside it.
fn harness_in(theme: Theme, selected: Signal<Option<usize>>, clicks: Signal<u32>) -> Harness {
    Harness::new(20, 8, move || {
        install_theme(theme.clone());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                "test_id": "host",
                style: host.clone(),
                Select { options: sizes(), selected: selected },
                box {
                    "test_id": "beside",
                    on_click: move || clicks.update(|n| *n += 1),
                    text("beside"),
                },
            }
        }
    })
}

fn trigger(h: &mut Harness) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    field_of(h, host)
}

/// The open list: the last child of the root, where the portal put it.
fn list(h: &mut Harness) -> Option<NodeId> {
    let doc = h.document();
    let last = *doc.node(doc.root()).unwrap().children.last().unwrap();
    let style = doc.resolved_style(last).unwrap();
    style.stacking_context.then_some(last)
}

fn open(h: &mut Harness) {
    let trigger = trigger(h);
    h.focus(trigger);
    h.press(KeyCode::Enter);
}

#[test]
fn the_field_shows_the_selection_at_the_widest_options_width() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    assert_eq!(h.row(0).trim_end(), " Small  ▾ beside");

    selected.set(Some(1));
    assert_eq!(h.row(0).trim_end(), " Medium ▾ beside");
}

#[test]
fn opening_draws_the_list_below_the_field_over_what_is_there() {
    let mut h = harness(state(Some(1)), state(0));
    open(&mut h);
    assert!(list(&mut h).is_some());
    assert_eq!(h.row(1).trim_end(), "");
    assert_eq!(h.row(2).trim_end(), " Small");
    assert_eq!(h.row(3).trim_end(), " Medium ✓");
    assert_eq!(h.row(4).trim_end(), " Large");
}

#[test]
fn a_bordered_select_frames_the_field_and_the_list() {
    let theme = Theme {
        shape: Shape {
            field: Surface::Bordered,
            focus: FocusMark::Ring,
            row: RowHighlight::Fill,
            ..Shape::default()
        },
        ..ringed()
    };
    let mut h = harness_in(theme, state(Some(1)), state(0));
    assert_eq!(h.row(0).trim_end(), "╭──────────╮beside");
    assert_eq!(h.row(1).trim_end(), "│ Medium ▾ │");
    assert_eq!(h.row(2).trim_end(), "╰──────────╯");
    open(&mut h);
    assert_eq!(h.row(3).trim_end(), "╭──────────╮");
    assert_eq!(h.row(4).trim_end(), "│ Small    │");
    assert_eq!(h.row(5).trim_end(), "│ Medium ✓ │");
    assert_eq!(h.row(6).trim_end(), "│ Large    │");
    assert_eq!(h.row(7).trim_end(), "╰──────────╯");
}

#[test]
fn a_click_opens_it_too() {
    let mut h = harness(state(Some(0)), state(0));
    h.click_text("Small");
    assert!(list(&mut h).is_some());
}

#[test]
fn up_down_and_enter_pick_an_option_and_give_focus_back() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    open(&mut h);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    h.press(KeyCode::Up);
    assert_eq!(selected.get(), Some(0));
    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), Some(1));
    assert!(list(&mut h).is_none());
    assert_eq!(h.document().focused(), Some(trigger(&mut h)));
}

#[test]
fn the_highlight_starts_on_the_selection_in_the_accent() {
    let mut h = harness(state(Some(2)), state(0));
    open(&mut h);
    let popover = list(&mut h).unwrap();
    let doc = h.document();
    let frame = doc.node(popover).unwrap().children[0];
    let list = *doc.node(frame).unwrap().children.last().unwrap();
    let rows: Vec<NodeId> = doc
        .node(list)
        .unwrap()
        .children
        .into_iter()
        .filter(|&row| !doc.node(row).unwrap().children.is_empty())
        .collect();
    let background = |row| doc.resolved_style(row).unwrap().background;
    let dark = Palette::dark();
    assert_eq!(background(rows[2]), Some(literal(&dark.accent)));
    assert_eq!(background(rows[0]), None);
}

#[test]
fn escape_closes_it_without_changing_the_selection() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    open(&mut h);
    h.press(KeyCode::Down);
    h.press(KeyCode::Esc);
    assert!(list(&mut h).is_none());
    assert_eq!(selected.get(), Some(0));
}

#[test]
fn clicking_an_option_picks_it() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    open(&mut h);
    h.click_text("Large");
    assert_eq!(selected.get(), Some(2));
    assert!(list(&mut h).is_none());
}

#[test]
fn a_press_outside_closes_it_and_reaches_nothing_else() {
    let (selected, clicks) = (state(Some(0)), state(0));
    let mut h = harness(selected, clicks);
    open(&mut h);
    h.press(KeyCode::Down);
    h.click(19, 7);
    assert!(list(&mut h).is_none());
    assert_eq!(selected.get(), Some(0));

    // On the field itself, the press closes the list rather than reopening it on release.
    open(&mut h);
    h.click_text("Small");
    assert!(list(&mut h).is_none());

    // Beside the field, the press closes the list without clicking the label underneath.
    open(&mut h);
    h.click_text("beside");
    assert!(list(&mut h).is_none());
    assert_eq!(clicks.get(), 0);
    h.click_text("beside");
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_disabled_select_stays_closed() {
    let mut h = Harness::new(16, 6, || {
        install_theme(ringed());
        view! { box { Select { options: sizes(), selected: state(Some(0)), disabled: true } } }
    });
    h.click_text("Small");
    assert!(list(&mut h).is_none());
}

#[test]
fn the_list_takes_the_theme_the_field_is_in() {
    let mut light = Palette::light();
    light.popover = Color::red();
    let theme = Theme {
        palette: light,
        ..Theme::light()
    };
    let mut h = Harness::new(16, 8, move || {
        install_theme(ringed());
        view! {
            box {
                ThemeScope {
                    theme: theme.clone(),
                    box { "test_id": "host", Select { options: sizes(), selected: state(Some(0)) } },
                },
            }
        }
    });
    open(&mut h);
    let list = list(&mut h).unwrap();
    assert_eq!(
        h.document().resolved_style(list).unwrap().background,
        Some(ResolvedColor::red())
    );
}

#[test]
fn the_list_covers_content_that_comes_after_the_field() {
    let mut h = Harness::new(16, 8, || {
        install_theme(ringed());
        let mut column = Style::new();
        column.flex_direction(tuidom::style::FlexDirection::Column);
        column.align_items(AlignItems::FlexStart);
        view! {
            box {
                "test_id": "host",
                style: column.clone(),
                Select { options: sizes(), selected: state(Some(0)) },
                text("xxxxxxxxxxxxxxxx"),
            }
        }
    });
    open(&mut h);
    assert_eq!(h.row(1), "          xxxxxx");
}

#[test]
fn clicks_that_wobble_open_the_list_and_pick_a_row_without_selecting() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    crate::test_support::wobble(&mut h, "Small");
    assert!(list(&mut h).is_some());
    crate::test_support::wobble(&mut h, "Large");
    assert_eq!(selected.get(), Some(2));
    assert_eq!(h.document().selection(), None);
}

#[test]
fn hovering_an_option_highlights_it_for_enter() {
    let selected = state(Some(0));
    let mut h = harness(selected, state(0));
    open(&mut h);
    let (x, y) = h.find_text("Large").unwrap();
    h.runtime().simulate_mouse_move(x, y);
    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), Some(2));
}

#[test]
fn a_label_sits_above_the_field_and_the_list_opens_below_the_field() {
    let mut h = Harness::new(20, 8, || {
        install_theme(ringed());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                Select { options: sizes(), selected: state(Some(0)), label: "Size" },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "Size");
    assert_eq!(h.row(1).trim_end(), " Small  ▾");

    h.click_text("Size");
    let focused = h.document().focused().unwrap();
    assert!(h.document().screen_rect(focused).unwrap().y == 1);
    h.press(KeyCode::Enter);
    assert!(list(&mut h).is_some());
    assert_eq!(h.row(3).trim_end(), " Small  ✓");
}

#[test]
fn a_long_list_shows_eight_options_and_scrolls_to_the_selection() {
    let options: Vec<String> = (0..20).map(|i| format!("Option {i:02}")).collect();
    let mut h = Harness::new(24, 16, move || {
        install_theme(ringed());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                "test_id": "host",
                style: host.clone(),
                Select { options: options.clone(), selected: state(Some(15)) },
            }
        }
    });
    open(&mut h);
    let below = h.screen().lines().skip(1).collect::<Vec<_>>().join("\n");
    let shown: Vec<usize> = (0..20)
        .filter(|i| below.contains(&format!("Option {i:02}")))
        .collect();
    assert_eq!(shown, (8..16).collect::<Vec<_>>());
}

#[test]
fn a_long_error_is_cut_at_the_fields_width_instead_of_widening_it() {
    let mut h = Harness::new(30, 4, || {
        install_theme(ringed());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                Select {
                    options: sizes(),
                    selected: state(Some(0)),
                    error: "Pick a size before saving",
                },
                text("beside"),
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), " Small  ▾ beside");
    assert_eq!(h.row(1).trim_end(), "Pick a siz");
}

fn with_placeholder(selected: Signal<Option<usize>>) -> Harness {
    Harness::new(24, 6, move || {
        install_theme(ringed());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                Select { options: sizes(), selected: selected, placeholder: "Pick a size" },
            }
        }
    })
}

/// The label of the highlighted row in the open list.
fn highlighted(h: &mut Harness) -> String {
    let accent = shown(&ringed(), "--accent");
    let rows = h.screen().lines().count() as i32;
    (1..rows)
        .find(|&y| h.cell(1, y).unwrap().bg == Some(accent))
        .map(|y| h.row(y).trim().to_string())
        .unwrap_or_default()
}

#[test]
fn with_nothing_chosen_the_placeholder_shows_muted_and_sets_the_width() {
    let selected = state(None);
    let mut h = with_placeholder(selected);
    assert_eq!(h.row(0).trim_end(), " Pick a size ▾");
    let muted = Some(shown(&ringed(), "--muted-foreground"));
    assert_eq!(cell(&mut h, "Pick").fg, muted);

    // Choosing keeps the width the placeholder gave the field.
    selected.set(Some(0));
    assert_eq!(h.row(0).trim_end(), " Small       ▾");
    assert_ne!(cell(&mut h, "Small").fg, muted);
}

#[test]
fn picking_from_nothing_chosen_writes_the_index() {
    let selected = state(None);
    let mut h = with_placeholder(selected);
    h.click_text("Pick");
    assert!(h.find_text("✓").is_none());
    assert_eq!(highlighted(&mut h), "Small");
    h.press(KeyCode::Down);
    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), Some(1));

    h.click_text("Medium");
    assert_eq!(highlighted(&mut h), "Medium      ✓");
}

#[test]
fn an_index_past_the_end_reads_as_nothing_chosen() {
    let selected = state(Some(7));
    let mut h = with_placeholder(selected);
    assert_eq!(h.row(0).trim_end(), " Pick a size ▾");
    h.click_text("Pick");
    assert!(h.find_text("✓").is_none());
    assert_eq!(highlighted(&mut h), "Small");
    assert_eq!(selected.get(), Some(7));
}

/// The dark theme with the ring as its focus mark, which these tests were written against.
fn ringed() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            row: RowHighlight::Fill,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}
