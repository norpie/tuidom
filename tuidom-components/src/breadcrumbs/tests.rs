use tuidom::event::KeyCode;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{cell, marking, shown};
use crate::theme::{FocusMark, Theme, install_theme};

fn items() -> Vec<String> {
    ["home", "src", "view"].map(String::from).to_vec()
}

/// Breadcrumbs after a focusable box, recording each selection.
fn harness(selected: Signal<Vec<usize>>) -> Harness {
    Harness::new(30, 1, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { "test_id": "before", focusable: true, text("x ") },
                Breadcrumbs {
                    items: items(),
                    on_select: move |i: usize| selected.update(|s| s.push(i)),
                },
            }
        }
    })
}

fn focused_text(h: &mut Harness) -> Option<String> {
    let doc = h.document();
    let node = doc.focused()?;
    let child = doc.node(node)?.children.first().copied()?;
    match doc.node(child)?.kind {
        tuidom::NodeKindView::Text { content, .. } => Some(content.to_string()),
        _ => None,
    }
}

#[test]
fn parts_are_joined_by_separators() {
    let mut h = harness(state(Vec::new()));
    assert_eq!(h.row(0), "x home › src › view");
}

#[test]
fn separators_are_faint() {
    let mut h = harness(state(vec![]));
    let (x, y) = h.find_text("›").unwrap();
    let fg = h.cell(x, y).unwrap().fg;
    assert_eq!(fg, Some(shown(&Theme::dark(), "--faint-foreground")));
}

#[test]
fn links_are_muted_and_the_current_part_is_bright() {
    let mut h = harness(state(vec![]));
    let theme = Theme::dark();
    assert_eq!(
        cell(&mut h, "home").fg,
        Some(shown(&theme, "--muted-foreground"))
    );
    assert_eq!(cell(&mut h, "view").fg, Some(shown(&theme, "--foreground")));
}

#[test]
fn the_focused_link_shows_the_focus_mark() {
    for (mark, color, underline) in [
        (FocusMark::Ring, "--ring", false),
        (FocusMark::Reverse, "--background", false),
        (FocusMark::Underline, "--muted-foreground", true),
    ] {
        let mut h = Harness::new(30, 1, move || {
            install_theme(marking(mark));
            view! { box { Breadcrumbs { items: items() } } }
        });
        h.press(KeyCode::Tab);
        let drawn = cell(&mut h, "src");
        assert_eq!(drawn.fg, Some(shown(&Theme::dark(), color)), "{mark:?}");
        assert_eq!(drawn.underline, underline, "{mark:?}");
    }
}

#[test]
fn a_click_on_a_link_selects_it_and_the_last_part_is_not_a_link() {
    let selected = state(Vec::new());
    let mut h = harness(selected);
    h.click_text("home");
    h.click_text("view");
    assert_eq!(selected.get(), vec![0]);
}

#[test]
fn tab_lands_on_the_last_link_and_arrows_move_along_the_links() {
    let selected = state(Vec::new());
    let mut h = harness(selected);
    let before = h.find_attr("test_id", "before").unwrap();
    h.focus(before);
    h.press(KeyCode::Tab);
    assert_eq!(focused_text(&mut h).as_deref(), Some("src"));

    h.press(KeyCode::Left);
    assert_eq!(focused_text(&mut h).as_deref(), Some("home"));
    h.press(KeyCode::Enter);
    assert_eq!(selected.get(), vec![0]);

    // Right stops at the last link rather than reaching the current part.
    h.press(KeyCode::Right);
    h.press(KeyCode::Right);
    assert_eq!(focused_text(&mut h).as_deref(), Some("src"));
}
