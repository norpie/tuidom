use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, ResolvedStyle, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{literal, shown};
use crate::theme::{FocusMark, Palette, Shape, Theme, install_theme};

fn names() -> Vec<String> {
    ["One", "Two", "Three"].map(String::from).to_vec()
}

/// Tabs whose pane names the active tab, with focusable boxes beside and below.
fn harness(selected: Signal<usize>) -> Harness {
    harness_with(state(names()), selected)
}

fn harness_with(tabs: Signal<Vec<String>>, selected: Signal<usize>) -> Harness {
    Harness::new(30, 3, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        view! {
            box {
                style: column.clone(),
                box {
                    Tabs {
                        tabs: tabs.get(),
                        selected: selected,
                        match selected.get() {
                            0 => text("pane one"),
                            1 => text("pane two"),
                            _ => text("pane three"),
                        }
                    },
                    box { "test_id": "beside", focusable: true, text("|") },
                },
                box { "test_id": "below", focusable: true, text("below") },
            }
        }
    })
}

/// The strip and the box of each tab in it.
fn strip(h: &mut Harness) -> (NodeId, Vec<NodeId>) {
    let doc = h.document();
    let mut node = doc.root();
    // root → column → row → Tabs column → strip
    for _ in 0..4 {
        node = doc.node(node).unwrap().children[0];
    }
    let tabs = doc.node(node).unwrap().children;
    (node, tabs)
}

fn resolved(h: &Harness, node: NodeId) -> ResolvedStyle {
    h.document().resolved_style(node).unwrap()
}

fn label(h: &Harness, tab: NodeId) -> ResolvedStyle {
    let text = h.document().node(tab).unwrap().children[0];
    resolved(h, text)
}

#[test]
fn the_strip_shows_every_tab_and_the_pane_follows_the_selection() {
    let selected = state(0);
    let mut h = harness(selected);
    assert_eq!(h.row(0).trim_end(), "  One    Two    Three  |");
    assert_eq!(h.row(1).trim_end(), "pane one");
    selected.set(2);
    assert_eq!(h.row(1).trim_end(), "pane three");
}

/// How light the strip is drawn under `needle`: the red channel, since the palette is gray.
fn shade(h: &mut Harness, needle: &str) -> u8 {
    let (x, y) = h.find_text(needle).unwrap();
    h.cell(x, y).unwrap().bg.unwrap().r
}

#[test]
fn the_active_tab_is_filled_with_the_accent_and_the_rest_sit_on_the_screen() {
    let mut h = harness(state(1));
    let (strip, tabs) = strip(&mut h);
    let dark = Palette::dark();
    let theme = Theme::dark();
    assert_eq!(resolved(&h, strip).background, None);
    assert_eq!(resolved(&h, tabs[0]).background, None);
    assert_eq!(label(&h, tabs[1]).color, literal(&dark.foreground));
    assert_eq!(label(&h, tabs[0]).color, literal(&dark.muted_foreground));

    let (x, y) = h.find_text("Two").unwrap();
    let active = h.cell(x, y).unwrap();
    assert_eq!(active.bg, Some(shown(&theme, "--accent")));
    assert_eq!(active.fg, Some(shown(&theme, "--foreground")));
    assert!(active.bold);
    let (x, y) = h.find_text("One").unwrap();
    let inactive = h.cell(x, y).unwrap();
    assert_eq!(inactive.bg, Some(shown(&theme, "--background")));
    assert_eq!(inactive.fg, Some(shown(&theme, "--muted-foreground")));
    assert!(!inactive.bold);
}

#[test]
fn under_the_bar_a_focused_tab_draws_it_in_its_padding_over_a_fill_and_does_not_move() {
    let mut h = harness(state(0));
    let theme = Theme::dark();
    let (x, y) = h.find_text("Two").unwrap();
    h.runtime().simulate_mouse_move(x, y);
    let (after, _) = h.find_text("Two").unwrap();
    assert_eq!(after, x);
    // The tab starts two cells of padding before its label.
    let bar = h.cell(x - 2, y).unwrap();
    assert_eq!(bar.text, "\u{2503}");
    assert_eq!(bar.fg, Some(shown(&theme, "--ring")));
    assert_eq!(bar.bg, Some(shown(&theme, "--background")));
    assert_eq!(h.cell(x, y).unwrap().bg, Some(shown(&theme, "--muted")));
    assert_eq!(h.row(0).trim_end(), "  One  \u{2503} Two    Three  |");
}

#[test]
fn a_ring_tints_the_fill_from_the_accent_on_the_active_tab_and_the_muted_on_the_others() {
    let theme = Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    let mut h = Harness::new(30, 3, {
        let theme = theme.clone();
        move || {
            install_theme(theme.clone());
            view! { Tabs { tabs: names(), selected: state(0), text("pane") } }
        }
    });
    let plain = |h: &mut Harness, name: &str| {
        let (x, y) = h.find_text(name).unwrap();
        h.cell(x, y).unwrap().bg
    };
    let (active_before, other_before) = (plain(&mut h, "One"), plain(&mut h, "Two"));
    let (x, y) = h.find_text("Two").unwrap();
    h.runtime().simulate_mouse_move(x, y);
    assert_ne!(plain(&mut h, "Two"), other_before);
    assert_ne!(plain(&mut h, "Two"), active_before);
    assert_ne!(plain(&mut h, "Two"), Some(shown(&theme, "--muted")));
    assert_eq!(plain(&mut h, "One"), active_before);
}

#[test]
fn tab_reaches_the_active_tab_and_left_and_right_move_focus_and_selection_together() {
    let selected = state(0);
    let mut h = harness(selected);
    let (_, tabs) = strip(&mut h);
    h.press(KeyCode::Tab);
    assert_eq!(h.document().focused(), Some(tabs[0]));
    h.press(KeyCode::Right);
    h.press(KeyCode::Right);
    assert_eq!(selected.get(), 2);
    assert_eq!(h.document().focused(), Some(tabs[2]));

    h.press(KeyCode::Right);
    assert_eq!(selected.get(), 2);
    assert_eq!(h.document().focused(), h.find_attr("test_id", "beside"));

    h.press(KeyCode::BackTab);
    assert_eq!(h.document().focused(), Some(tabs[2]));
    h.press(KeyCode::Left);
    assert_eq!(selected.get(), 1);
    h.press(KeyCode::Down);
    assert_eq!(h.document().focused(), h.find_attr("test_id", "below"));
}
#[test]
fn a_renamed_tab_redraws() {
    let tabs = state(names());
    let mut h = harness_with(tabs, state(0));
    tabs.update(|t| t[1] = "Deux".to_string());
    assert_eq!(h.row(0).trim_end(), "  One    Deux    Three  |");
}

#[test]
fn disabled_tabs_mute_the_strip_and_leave_the_content_alone() {
    let (selected, disabled) = (state(0), state(false));
    let clicks = state(0);
    let mut h = Harness::new(30, 3, move || {
        install_theme(Theme::dark());
        view! {
            box {
                Tabs {
                    tabs: names(),
                    selected: selected,
                    disabled: disabled,
                    box {
                        "test_id": "content",
                        focusable: true,
                        on_click: move || clicks.update(|n| *n += 1),
                        text("content"),
                    },
                },
            }
        }
    });
    let (x, y) = h.find_text("One").unwrap();
    let doc = h.document().clone();
    let first = doc
        .node(doc.node_at(x, y).unwrap())
        .unwrap()
        .parent
        .unwrap();
    let dark = Palette::dark();
    let unmarked = resolved(&h, first).border;
    h.focus(first);
    assert_ne!(resolved(&h, first).border, unmarked);

    disabled.set(true);
    h.screen();
    assert_eq!(doc.focused(), None);
    assert_eq!(resolved(&h, first).border, unmarked);
    assert_eq!(resolved(&h, first).background, Some(literal(&dark.muted)));
    let active = label(&h, first);
    assert_eq!(active.color, literal(&dark.muted_foreground));
    assert!(active.bold);

    h.click_text("Three");
    h.press(KeyCode::Right);
    h.press(KeyCode::Enter);
    assert!(doc.focus(first).is_err());
    assert_eq!(selected.get(), 0);

    h.click_text("content");
    assert_eq!(clicks.get(), 1);
    let content = h.find_attr("test_id", "content").unwrap();
    h.focus(content);
    assert_eq!(doc.focused(), Some(content));

    disabled.set(false);
    h.screen();
    assert_eq!(resolved(&h, first).background, Some(literal(&dark.accent)));
    assert_eq!(label(&h, first).color, literal(&dark.foreground));
    assert_eq!(resolved(&h, first).border, unmarked);
    h.click_text("Three");
    assert_eq!(selected.get(), 2);
}

#[test]
fn clicking_a_tab_activates_it() {
    let selected = state(0);
    let mut h = harness(selected);
    h.click_text("Three");
    assert_eq!(selected.get(), 2);
    assert_eq!(h.row(1).trim_end(), "pane three");
}

#[test]
fn hovering_a_tab_focuses_and_lightens_it_and_enter_activates_it() {
    let selected = state(0);
    let mut h = harness(selected);
    let (_, tabs) = strip(&mut h);
    let (strip_shade, active_shade) = (shade(&mut h, "Three"), shade(&mut h, "One"));
    let (x, y) = h.find_text("Two").unwrap();
    h.runtime().simulate_mouse_move(x, y);
    assert_eq!(h.document().focused(), Some(tabs[1]));
    assert_eq!(
        label(&h, tabs[1]).color,
        literal(&Palette::dark().foreground)
    );
    let focused_shade = shade(&mut h, "Two");
    assert!(strip_shade < focused_shade && focused_shade < active_shade);
    assert_eq!(selected.get(), 0);

    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), 1);
}
#[test]
fn a_click_that_wobbles_still_activates_the_tab_and_selects_nothing() {
    let selected = state(0);
    let mut h = harness(selected);
    crate::test_support::wobble(&mut h, "Three");
    assert_eq!(selected.get(), 2);
    assert_eq!(h.document().selection(), None);
}
