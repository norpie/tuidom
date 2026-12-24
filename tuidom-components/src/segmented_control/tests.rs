use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, FlexWrap, Length, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::literal;
use crate::theme::{Palette, Theme, install_theme};

fn options() -> Vec<String> {
    ["Day", "Week", "Month"].map(String::from).to_vec()
}

/// A focusable box, then the control, then another focusable box.
fn harness(selected: Signal<usize>) -> Harness {
    Harness::new(40, 1, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { "test_id": "before", focusable: true, text("a ") },
                SegmentedControl { options: options(), selected: selected },
                box { "test_id": "after", focusable: true, text(" b") },
            }
        }
    })
}

/// The segment box holding `label`.
fn segment(h: &mut Harness, label: &str) -> NodeId {
    let (x, y) = h.find_text(label).unwrap();
    let doc = h.document();
    let text = doc.node_at(x, y).unwrap();
    doc.node(text).unwrap().parent.unwrap()
}

fn fill(h: &mut Harness, label: &str) -> Option<ResolvedColor> {
    let segment = segment(h, label);
    h.document().resolved_style(segment).unwrap().background
}

#[test]
fn the_selected_segment_is_filled() {
    let selected = state(1);
    let mut h = harness(selected);
    assert_eq!(h.row(0), "a   Day    Week    Month   b");
    let primary = literal(&Palette::dark().primary);
    assert_eq!(fill(&mut h, "Week"), Some(primary));
    assert_ne!(fill(&mut h, "Day"), Some(primary));
}

#[test]
fn a_click_selects_a_segment() {
    let selected = state(0);
    let mut h = harness(selected);
    h.click_text("Month");
    assert_eq!(selected.get(), 2);
}

#[test]
fn tab_lands_on_the_selected_segment_and_arrows_move_the_selection() {
    let selected = state(1);
    let mut h = harness(selected);
    let before = h.find_attr("test_id", "before").unwrap();
    h.focus(before);
    h.press(KeyCode::Tab);
    let week = segment(&mut h, "Week");
    assert_eq!(h.document().focused(), Some(week));

    h.press(KeyCode::Right);
    assert_eq!(selected.get(), 2);
    let month = segment(&mut h, "Month");
    assert_eq!(h.document().focused(), Some(month));

    // At the last segment Right leaves the control.
    h.press(KeyCode::Right);
    let after = h.find_attr("test_id", "after").unwrap();
    assert_eq!(h.document().focused(), Some(after));
    assert_eq!(selected.get(), 2);
}

#[test]
fn a_disabled_control_is_muted_and_takes_no_focus_and_no_change() {
    let (selected, disabled) = (state(1), state(false));
    let mut h = Harness::new(40, 1, move || {
        install_theme(Theme::dark());
        view! {
            box {
                SegmentedControl { options: options(), selected: selected, disabled: disabled },
            }
        }
    });
    let dark = Palette::dark();
    let day = fill(&mut h, "Day");
    let week = segment(&mut h, "Week");
    h.focus(week);

    disabled.set(true);
    h.screen();
    assert_eq!(h.document().focused(), None);
    assert_eq!(fill(&mut h, "Week"), Some(literal(&dark.border)));
    assert_eq!(fill(&mut h, "Day"), day);
    for label in ["Day", "Week", "Month"] {
        let segment = segment(&mut h, label);
        let text = h.document().children(segment)[0];
        assert_eq!(
            h.document().resolved_style(text).unwrap().color,
            literal(&dark.muted_foreground),
            "{label}"
        );
    }

    h.click_text("Month");
    h.press(KeyCode::Left);
    h.press(KeyCode::Enter);
    assert!(h.document().focus(week).is_err());
    assert_eq!(selected.get(), 1);

    disabled.set(false);
    h.screen();
    assert_eq!(fill(&mut h, "Week"), Some(literal(&dark.primary)));
    h.click_text("Month");
    assert_eq!(selected.get(), 2);
}

#[test]
fn a_row_too_narrow_for_it_keeps_the_bars_width() {
    let selected = state(0);
    let mut h = Harness::new(40, 2, move || {
        install_theme(Theme::dark());
        let mut row = Style::new();
        row.flex_direction(FlexDirection::Row);
        row.width(Length::Cells(20));
        row.flex_wrap(FlexWrap::Wrap);
        let mut group = Style::new();
        group.flex_direction(FlexDirection::Column);
        group.min_width(Length::Cells(0));
        view! {
            box {
                style: row.clone(),
                box {
                    style: group.clone(),
                    text("Period"),
                    SegmentedControl { options: options(), selected: selected },
                },
            }
        }
    });
    let row = h.row(1);
    for label in ["Day", "Week", "Month"] {
        assert!(row.contains(label), "{label:?} is clipped in {row:?}");
    }
    let day = segment(&mut h, "Day");
    let bar = h.document().node(day).unwrap().parent.unwrap();
    let rect = h.document().screen_rect(bar).unwrap();
    assert_eq!(rect.width, 24);
}
