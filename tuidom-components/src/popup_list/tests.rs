use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn items(count: usize) -> Vec<PopupRow> {
    (0..count)
        .map(|i| PopupRow {
            label: format!("Item {i}"),
            ..PopupRow::default()
        })
        .collect()
}

/// `rows` in a list body at its own width, capped at `max_rows`.
fn harness(
    rows: Vec<PopupRow>,
    highlight: Signal<Option<usize>>,
    max_rows: Option<u16>,
) -> Harness {
    Harness::new(20, 16, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                test_id: "host",
                style: host.clone(),
                ListBody {
                    rows: rows.clone(),
                    highlight: highlight,
                    max_rows: max_rows,
                    on_choose: |_| {},
                },
            }
        }
    })
}

fn frame(h: &mut Harness) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    h.document().get_node(host).unwrap().children[0]
}

fn focus_row(h: &mut Harness, index: usize) {
    let frame = frame(h);
    let doc = h.document();
    let rows = *doc.get_node(frame).unwrap().children.last().unwrap();
    let row = doc
        .get_children(rows)
        .into_iter()
        .find(|&row| doc.get_attr(row, "item").unwrap().as_deref() == Some(&*index.to_string()))
        .unwrap();
    h.focus(row);
}

fn shown(h: &mut Harness, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|i| h.find_text(&format!("Item {i} ")).is_some())
        .collect()
}

#[test]
fn a_capped_list_shows_only_max_rows_lines() {
    let mut h = harness(items(12), state(Some(0)), Some(4));
    assert_eq!(shown(&mut h, 12), vec![0, 1, 2, 3]);
}

#[test]
fn moving_the_highlight_past_an_edge_scrolls_it_back_into_view() {
    let highlight = state(Some(0));
    let mut h = harness(items(12), highlight, Some(4));
    focus_row(&mut h, 0);
    for _ in 0..4 {
        h.press(KeyCode::Down);
    }
    assert_eq!(highlight.get(), Some(4));
    assert_eq!(shown(&mut h, 12), vec![1, 2, 3, 4]);

    for _ in 0..4 {
        h.press(KeyCode::Up);
    }
    assert_eq!(shown(&mut h, 12), vec![0, 1, 2, 3]);
}

#[test]
fn a_highlight_set_before_the_first_layout_is_scrolled_to() {
    let mut h = harness(items(12), state(Some(10)), Some(4));
    assert_eq!(shown(&mut h, 12), vec![7, 8, 9, 10]);
}

#[test]
fn a_separator_takes_a_line_of_the_cap() {
    let mut rows = items(6);
    rows[2].separated = true;
    let highlight = state(Some(0));
    let mut h = harness(rows, highlight, Some(4));
    assert_eq!(shown(&mut h, 6), vec![0, 1, 2]);

    highlight.set(Some(3));
    assert_eq!(shown(&mut h, 6), vec![1, 2, 3]);
}

#[test]
fn only_a_list_over_its_cap_leaves_a_column_for_the_scrollbar() {
    let width = drawn_width(&mut harness(items(3), state(Some(0)), None));
    assert_eq!(
        drawn_width(&mut harness(items(3), state(Some(0)), Some(4))),
        width
    );
    assert_eq!(
        drawn_width(&mut harness(items(5), state(Some(0)), Some(4))),
        width + 1
    );
}

fn drawn_width(h: &mut Harness) -> u16 {
    let _ = h.screen();
    let frame = frame(h);
    h.document().screen_rect(frame).unwrap().width
}

#[test]
fn with_keep_focus_the_pointer_highlights_a_row_and_focus_stays_put() {
    let (highlight, chosen) = (state(Some(0)), state(Vec::new()));
    let mut h = Harness::new(20, 8, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        view! {
            box {
                style: host.clone(),
                box { test_id: "field", focusable: true, text("field") },
                ListBody {
                    rows: items(3),
                    highlight: highlight,
                    max_rows: None,
                    keep_focus: true,
                    on_choose: move |i| chosen.update(|c| c.push(i)),
                },
            }
        }
    });
    let field = h.find_attr("test_id", "field").unwrap();
    h.focus(field);
    let (x, y) = h.find_text("Item 2").unwrap();
    h.hover(x, y);
    assert_eq!(highlight.get(), Some(2));
    assert_eq!(h.document().focused(), Some(field));

    h.click_text("Item 1");
    assert_eq!(chosen.get(), vec![1]);
    assert_eq!(h.document().focused(), Some(field));
}

/// Item 0 and 1 under "Files", items 2 and 3 under "Edit".
fn headed(count: usize) -> Vec<PopupRow> {
    let mut rows = items(count);
    rows[0].heading = "Files".to_string();
    rows[2].heading = "Edit".to_string();
    rows
}

#[test]
fn headings_are_bold_at_the_label_column_with_a_blank_line_between_groups() {
    let mut h = harness(headed(4), state(Some(0)), None);
    let lines: Vec<String> = (1..8)
        .map(|y| h.row(y).trim().trim_start_matches('┃').trim().to_string())
        .collect();
    assert_eq!(
        lines,
        ["Files", "Item 0", "Item 1", "", "Edit", "Item 2", "Item 3"]
    );
    let (hx, hy) = h.find_text("Edit").unwrap();
    let (lx, _) = h.find_text("Item 2").unwrap();
    assert_eq!(hx, lx);
    let cell = h.cell(hx, hy).unwrap();
    assert!(cell.bold);
    assert_eq!(
        cell.fg,
        Some(crate::test_support::shown(
            &Theme::dark(),
            "--popover-foreground"
        ))
    );
    assert!(!h.cell(lx, hy + 1).unwrap().bold);
}

#[test]
fn a_heading_takes_lines_of_the_cap_and_keeps_the_highlight_in_view() {
    let highlight = state(Some(0));
    let mut h = harness(headed(4), highlight, Some(4));
    assert_eq!(shown(&mut h, 4), vec![0, 1]);

    highlight.set(Some(3));
    assert_eq!(shown(&mut h, 4), vec![2, 3]);
}

#[test]
fn a_separated_headed_row_draws_its_line_then_the_heading_without_a_blank() {
    let mut rows = items(2);
    rows[1].separated = true;
    rows[1].heading = "More".to_string();
    assert_eq!(line_count(&rows), 4);
    assert_eq!(line_of(&rows, 1), 3);
    let mut h = harness(rows, state(Some(0)), None);
    assert_eq!(h.row(3).trim(), "More");
    assert_eq!(h.row(4).trim(), "Item 1");
}
