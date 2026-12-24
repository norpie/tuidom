use tuidom::event::KeyCode;
use tuidom::style::ResolvedColor;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::{cell, literal, marking, shown};
use crate::theme::{FocusMark, Palette, Theme, install_theme};

fn harness(pages: usize, page: Signal<usize>) -> Harness {
    Harness::new(50, 1, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { "test_id": "before", focusable: true, text("a") },
                Pagination { pages: pages, page: page },
                box { "test_id": "after", focusable: true, text("b") },
            }
        }
    })
}

fn focus(h: &mut Harness) {
    let before = h.find_attr("test_id", "before").unwrap();
    h.focus(before);
    h.press(KeyCode::Tab);
}

/// The background of the box drawing `label`.
fn fill(h: &mut Harness, label: &str) -> Option<ResolvedColor> {
    let (x, y) = h.find_text(label).unwrap();
    let doc = h.document();
    let text = doc.node_at(x, y).unwrap();
    let slot = doc.node(text).unwrap().parent.unwrap();
    doc.resolved_style(slot).unwrap().background
}

#[test]
fn the_ends_and_the_neighbours_of_the_current_page_are_shown() {
    assert_eq!(
        slots(9, 20),
        [
            Slot::Page(0),
            Slot::Gap,
            Slot::Page(8),
            Slot::Page(9),
            Slot::Page(10),
            Slot::Gap,
            Slot::Page(19)
        ]
    );
    // A run of one page left out is shown rather than replaced by a gap.
    assert_eq!(slots(2, 5), (0..5).map(Slot::Page).collect::<Vec<_>>());
    assert_eq!(slots(0, 1), [Slot::Page(0)]);
    assert!(slots(0, 0).is_empty());
}

#[test]
fn the_row_shows_the_numbers_between_arrows_with_the_current_one_filled() {
    let mut h = harness(20, state(9));
    assert_eq!(h.row(0), "a ‹  1  …  9  10  11  …  20  › b");
    assert_eq!(fill(&mut h, "10"), Some(literal(&Palette::dark().primary)));
    assert_eq!(fill(&mut h, "9"), None);
}

#[test]
fn disabled_pages_are_muted_and_take_no_focus_and_no_change() {
    let (page, disabled) = (state(2), state(false));
    let mut h = Harness::new(50, 1, move || {
        install_theme(Theme::dark());
        view! { box { Pagination { pages: 5, page: page, disabled: disabled } } }
    });
    let dark = Palette::dark();
    let theme = Theme::dark();
    let color = |h: &mut Harness, label: &str| cell(h, label).fg.unwrap();
    let doc = h.document().clone();
    let control = doc.children(doc.root())[0];
    let control = doc.children(control)[0];
    h.focus(control);

    disabled.set(true);
    h.screen();
    assert_eq!(doc.focused(), None);
    assert_eq!(fill(&mut h, "3"), Some(literal(&dark.border)));
    for label in ["1", "3", "5"] {
        assert_eq!(color(&mut h, label), shown(&theme, "--muted-foreground"));
    }
    for arrow in ["‹", "›"] {
        assert_eq!(color(&mut h, arrow), shown(&theme, "--border"));
    }

    h.click_text("5");
    h.click_text("›");
    h.press(KeyCode::Right);
    h.press(KeyCode::Home);
    assert!(doc.focus(control).is_err());
    assert_eq!(page.get(), 2);

    disabled.set(false);
    h.screen();
    assert_eq!(fill(&mut h, "3"), Some(literal(&dark.primary)));
    assert_eq!(color(&mut h, "›"), shown(&theme, "--foreground"));
    h.click_text("5");
    assert_eq!(page.get(), 4);
}

#[test]
fn numbers_and_arrows_are_drawn_by_what_they_are() {
    let mut h = harness(5, state(0));
    let theme = Theme::dark();
    for (label, color) in [
        ("1", "--primary-foreground"),
        ("2", "--muted-foreground"),
        ("‹", "--border"),
        ("›", "--foreground"),
    ] {
        assert_eq!(
            cell(&mut h, label).fg,
            Some(shown(&theme, color)),
            "{label}"
        );
    }
}

#[test]
fn the_focused_current_page_shows_the_focus_mark() {
    for (mark, color, underline) in [
        (FocusMark::Ring, "--background", false),
        (FocusMark::Reverse, "--background", false),
        (FocusMark::Underline, "--primary-foreground", true),
    ] {
        let mut h = Harness::new(40, 1, move || {
            install_theme(marking(mark));
            view! { box { Pagination { pages: 5, page: state(2) } } }
        });
        h.press(KeyCode::Tab);
        let drawn = cell(&mut h, "3");
        assert_eq!(drawn.fg, Some(shown(&Theme::dark(), color)), "{mark:?}");
        assert_eq!(drawn.underline, underline, "{mark:?}");
    }
}

#[test]
fn clicks_on_numbers_and_arrows_move_the_page() {
    let page = state(9);
    let mut h = harness(20, page);
    h.click_text("20");
    assert_eq!(page.get(), 19);
    h.click_text("›");
    assert_eq!(page.get(), 19);
    h.click_text("‹");
    assert_eq!(page.get(), 18);
}

#[test]
fn arrow_keys_move_a_page_and_fall_through_at_the_ends() {
    let page = state(1);
    let mut h = harness(3, page);
    focus(&mut h);
    h.press(KeyCode::Left);
    assert_eq!(page.get(), 0);
    h.press(KeyCode::End);
    assert_eq!(page.get(), 2);

    h.press(KeyCode::Right);
    let after = h.find_attr("test_id", "after").unwrap();
    assert_eq!(h.document().focused(), Some(after));
    assert_eq!(page.get(), 2);
}
