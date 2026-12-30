use std::collections::HashSet;

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::headless::ScreenColor;
use tuidom::spans::SpanStyle;
use tuidom::style::{Length, Style};
use tuidom::{NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::test_support::shown;
use crate::theme::{FocusMark, RowHighlight, Shape, Theme, install_theme};

fn columns() -> Vec<Column> {
    vec![Column::new("Name", 8), Column::new("Size", 4)]
}

/// A 50-row table `width` cells wide and six tall, its first row's name read from `first`.
fn harness(
    width: u16,
    first: Signal<String>,
    selected: Signal<usize>,
    activated: Signal<Vec<usize>>,
) -> Harness {
    Harness::new(width, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| match (row, column) {
                        (0, 0) => first.get(),
                        (row, 0) => format!("file_{row}"),
                        (row, _) => format!("{}", row * 10),
                    },
                    selected: selected,
                    on_activate: move |i| activated.update(|a| a.push(i)),
                    style: style.clone(),
                },
            }
        }
    })
}

fn wide() -> Harness {
    harness(24, state("file_0".to_string()), state(0), state(Vec::new()))
}

fn table(h: &mut Harness) -> NodeId {
    let host = h.find_attr("test_id", "host").unwrap();
    h.document().children(host)[0]
}

/// The header box and the body's scroll container.
fn parts(h: &mut Harness) -> (NodeId, NodeId) {
    let table = table(h);
    let children = h.document().children(table);
    (children[0], children[1])
}

/// Body row `y` without the scrollbar in the last column.
fn body_row(h: &mut Harness, y: i32) -> String {
    let row = h.row(y);
    let count = row.chars().count();
    let row: String = row.chars().take(count - 1).collect();
    row.trim_end().to_string()
}

#[test]
fn a_header_and_a_line_sit_above_the_rows() {
    let mut h = wide();
    assert_eq!(h.row(0).trim_end(), "Name     │ Size");
    assert_eq!(h.row(1), "─".repeat(24));
    assert_eq!(body_row(&mut h, 2), "file_0   │ 0");
    assert_eq!(body_row(&mut h, 3), "file_1   │ 10");
}

#[test]
fn text_wider_than_its_column_is_cut_short() {
    let first = state("a_very_long_name".to_string());
    let mut h = harness(24, first, state(0), state(Vec::new()));
    assert_eq!(body_row(&mut h, 2), "a_very_… │ 0");
}

#[test]
fn a_cut_cell_counts_a_tab_as_the_one_column_it_takes() {
    assert_eq!(fit("a\t\t\t\tbcdef", 6), "a\t\t\t\t…");
    let cut = fit_spans(vec![Span::plain("a\t\t"), Span::plain("\t\tbcdef")], 6);
    let text: String = cut.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(text, "a\t\t\t\t…");
}

#[test]
fn a_cell_follows_the_signals_it_reads() {
    let first = state("before".to_string());
    let mut h = harness(24, first, state(0), state(Vec::new()));
    assert_eq!(body_row(&mut h, 2), "before   │ 0");
    first.set("after".to_string());
    assert_eq!(body_row(&mut h, 2), "after    │ 0");
}

#[test]
fn the_header_stays_while_the_selection_scrolls_the_rows() {
    let (selected, activated) = (state(0), state(Vec::new()));
    let mut h = harness(24, state("file_0".to_string()), selected, activated);
    let table = table(&mut h);
    h.focus(table);
    for _ in 0..5 {
        h.press(KeyCode::Down);
    }
    assert_eq!(selected.get(), 5);
    assert_eq!(h.row(0).trim_end(), "Name     │ Size");
    assert_eq!(body_row(&mut h, 2), "file_2   │ 20");
    assert_eq!(body_row(&mut h, 5), "file_5   │ 50");

    h.press(KeyCode::PageDown);
    assert_eq!(selected.get(), 9);
    h.press(KeyCode::Enter);
    assert_eq!(activated.get(), vec![9]);

    h.click_text("file_7");
    assert_eq!(selected.get(), 7);
}

#[test]
fn a_right_press_selects_and_focuses_without_activating() {
    let (selected, activated) = (state(0), state(Vec::new()));
    let mut h = harness(24, state("file_0".to_string()), selected, activated);
    let (x, y) = h.find_text("file_2").unwrap();
    h.right_click(x, y);
    assert_eq!(selected.get(), 2);
    assert_eq!(h.document().focused(), Some(table(&mut h)));
    assert!(activated.get().is_empty());
}

#[test]
fn the_header_follows_the_rows_sideways_and_back() {
    let mut h = harness(10, state("file_0".to_string()), state(0), state(Vec::new()));
    let (header, body) = parts(&mut h);
    h.document().scroll_to(body, 5, 0).unwrap();
    assert_eq!(h.row(0), "    │ Size");
    assert!(h.row(2).starts_with("0   │ 0"));
    // The selected row's fill runs the whole width of the columns, not just the first screen.
    let fill = h.cell(0, 2).unwrap().bg;
    assert_eq!(h.cell(8, 2).unwrap().bg, fill);
    assert_ne!(h.cell(8, 3).unwrap().bg, fill);

    h.document().scroll_to(header, 2, 0).unwrap();
    assert_eq!(h.document().scroll_offset(body).x, 2);
    assert_eq!(h.row(0), "me     │ S");
}

#[test]
fn growing_in_a_bounded_column_stays_inside_it() {
    let mut h = Harness::new(24, 10, move || {
        install_theme(filled());
        let mut host = Style::new();
        host.flex_direction(tuidom::style::FlexDirection::Column);
        host.width(Length::Percent(100.0));
        host.height(Length::Cells(6));
        let mut grow = Style::new();
        grow.flex_grow(1.0);
        view! {
            box {
                style: host.clone(),
                Table {
                    columns: columns(),
                    count: 10_000,
                    cell: move |(row, _): (usize, usize)| format!("file_{row}"),
                    selected: state(0),
                    style: grow.clone(),
                },
            }
        }
    });
    assert!(h.row(5).contains("file_3"), "{:?}", h.row(5));
    assert_eq!(h.row(6), "");
}

/// A table 24 cells wide and six tall with `n` columns four cells wide, titled `c0`, `c1`, …,
/// each cell reading `row.column`. Key presses the table leaves alone reach `keys`.
fn many(n: usize, keys: Signal<Vec<KeyCode>>) -> Harness {
    Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        let columns: Vec<Column> = (0..n).map(|c| Column::new(format!("c{c}"), 4)).collect();
        view! {
            box {
                "test_id": "host",
                on_key_press: move |ev| keys.update(|keys| keys.push(ev.code)),
                Table {
                    columns: columns.clone(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| format!("{row}.{column}"),
                    selected: state(0),
                    style: style.clone(),
                },
            }
        }
    })
}

/// The trimmed content of every text node under `node`, in tree order.
fn texts(h: &mut Harness, node: NodeId) -> Vec<String> {
    let doc = h.document().clone();
    let mut found = Vec::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let Some(view) = doc.node(node) else {
            continue;
        };
        if let NodeKindView::Text { content, .. } = view.kind {
            found.push(content.trim().to_string());
        }
        stack.extend(view.children.into_iter().rev());
    }
    found
}

fn titles(h: &mut Harness) -> Vec<String> {
    let (header, _) = parts(h);
    texts(h, header)
        .into_iter()
        .filter(|text| text.starts_with('c'))
        .collect()
}

fn first_row_cells(h: &mut Harness) -> usize {
    let (_, body) = parts(h);
    texts(h, body)
        .iter()
        .filter(|text| text.starts_with("0."))
        .count()
}

#[test]
fn only_the_columns_in_view_are_materialized() {
    let mut h = many(40, state(Vec::new()));
    assert!(h.row(0).starts_with("c0   │ c1"));
    assert!(h.row(2).starts_with("0.0  │ 0.1"));
    // Four columns in view and two past the right edge.
    let expected: Vec<String> = (0..6).map(|c| format!("c{c}")).collect();
    assert_eq!(titles(&mut h), expected);
    assert_eq!(first_row_cells(&mut h), 6);
}

#[test]
fn the_header_shows_the_columns_the_rows_scrolled_to() {
    let mut h = many(40, state(Vec::new()));
    let (_, body) = parts(&mut h);
    // Column 20 starts after the first column and nineteen more, each with its separator.
    h.document().scroll_to(body, 4 + 19 * 7, 0).unwrap();
    assert!(h.row(0).starts_with(" │ c20"), "{:?}", h.row(0));
    assert!(h.row(2).starts_with(" │ 0.20"), "{:?}", h.row(2));
    let expected: Vec<String> = (18..26).map(|c| format!("c{c}")).collect();
    assert_eq!(titles(&mut h), expected);
    assert_eq!(first_row_cells(&mut h), 8);
}

#[test]
fn left_and_right_scroll_a_column_at_a_time() {
    let keys = state(Vec::new());
    let mut h = many(40, keys);
    let (node, body) = (table(&mut h), parts(&mut h).1);
    h.focus(node);

    h.press(KeyCode::Right);
    assert_eq!(h.document().scroll_offset(body).x, 4);
    h.press(KeyCode::Right);
    assert_eq!(h.document().scroll_offset(body).x, 11);
    assert!(h.row(0).starts_with(" │ c2"), "{:?}", h.row(0));
    h.press(KeyCode::Left);
    assert_eq!(h.document().scroll_offset(body).x, 4);

    // A column cut at the left edge is brought back whole first.
    h.document().scroll_to(body, 6, 0).unwrap();
    h.press(KeyCode::Left);
    assert_eq!(h.document().scroll_offset(body).x, 4);
    h.press(KeyCode::Left);
    assert_eq!(h.document().scroll_offset(body).x, 0);
    assert_eq!(keys.get(), Vec::new());
}

#[test]
fn left_and_right_pass_on_when_the_rows_cannot_move() {
    let keys = state(Vec::new());
    let mut h = many(40, keys);
    let (node, body) = (table(&mut h), parts(&mut h).1);
    h.focus(node);
    h.press(KeyCode::Left);
    assert_eq!(keys.get(), vec![KeyCode::Left]);

    h.document().scroll_to(body, u16::MAX, 0).unwrap();
    let end = h.document().scroll_offset(body).x;
    h.press(KeyCode::Right);
    assert_eq!(h.document().scroll_offset(body).x, end);
    assert_eq!(keys.get(), vec![KeyCode::Left, KeyCode::Right]);

    let keys = state(Vec::new());
    let mut h = many(2, keys);
    let fitting = table(&mut h);
    h.focus(fitting);
    h.press(KeyCode::Right);
    h.press(KeyCode::Left);
    assert_eq!(keys.get(), vec![KeyCode::Right, KeyCode::Left]);
}

/// A 50-row table `width` cells wide and six tall, its rows marked into `marked`.
fn marking(width: u16, marked: Signal<HashSet<usize>>) -> Harness {
    Harness::new(width, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| match column {
                        0 => format!("file_{row}"),
                        _ => format!("{}", row * 10),
                    },
                    selected: state(0),
                    marked: Some(marked),
                    style: style.clone(),
                },
            }
        }
    })
}

#[test]
fn marks_draw_in_a_column_before_the_first_with_the_header_in_line() {
    let marked = state(HashSet::new());
    let mut h = marking(24, marked);
    let table = table(&mut h);
    h.focus(table);
    h.press(KeyCode::Char(' '));
    assert_eq!(marked.get(), HashSet::from([0]));
    assert_eq!(h.row(0).trim_end(), "  Name     │ Size");
    assert_eq!(body_row(&mut h, 2), "✓ file_0   │ 0");
    assert_eq!(body_row(&mut h, 3), "  file_1   │ 10");
}

#[test]
fn rows_are_marked_as_a_lists_are() {
    let marked = state(HashSet::new());
    let mut h = marking(24, marked);
    let table = table(&mut h);
    h.focus(table);
    h.press_with(KeyCode::Down, KeyModifiers::SHIFT);
    h.press_with(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), HashSet::from([0, 1, 2]));
    let (x, y) = h.find_text("file_3").unwrap();
    h.click_with(x, y, KeyModifiers::CONTROL);
    assert_eq!(marked.get(), HashSet::from([0, 1, 2, 3]));
    h.press_with(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(marked.get().len(), 50);
    h.press(KeyCode::Esc);
    assert!(marked.get().is_empty());
}

#[test]
fn the_mark_column_scrolls_sideways_with_the_first() {
    let mut h = marking(12, state(HashSet::from([0])));
    let (table, body) = (table(&mut h), parts(&mut h).1);
    h.focus(table);
    h.press(KeyCode::Right);
    assert_ne!(h.document().scroll_offset(body).x, 0);
    let line = |row: String| row.chars().position(|c| c == '│');
    assert_eq!(line(h.row(0)), line(h.row(2)));
    assert!(line(h.row(0)).is_some());
    h.press(KeyCode::Left);
    assert!(h.row(0).starts_with("  Name"), "{:?}", h.row(0));
    assert!(h.row(2).starts_with("✓ file_0"), "{:?}", h.row(2));
}

fn sortable_columns() -> Vec<Column> {
    vec![
        Column::new("Name", 8).sortable(),
        Column::new("Size", 6).sortable(),
        Column::new("Kind", 6),
    ]
}

/// A 50-row table `width` cells wide, sorted into `sort`, under a box recording the keys that
/// reach it.
fn sorting(width: u16, sort: Signal<Option<Sort>>, keys: Signal<Vec<KeyCode>>) -> Harness {
    Harness::new(width, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                on_key_press: move |ev| keys.update(|k| k.push(ev.code)),
                Table {
                    columns: sortable_columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| format!("{row}:{column}"),
                    selected: state(0),
                    sort: Some(sort),
                    style: style.clone(),
                },
            }
        }
    })
}

#[test]
fn the_sorted_column_ends_in_an_arrow_for_its_direction() {
    let sort = state(Some(Sort {
        column: 1,
        descending: false,
    }));
    let mut h = sorting(27, sort, state(Vec::new()));
    assert_eq!(h.row(0).trim_end(), "Name     │ Size ▲ │ Kind");
    sort.set(Some(Sort {
        column: 1,
        descending: true,
    }));
    assert_eq!(h.row(0).trim_end(), "Name     │ Size ▼ │ Kind");
    sort.set(None);
    assert_eq!(h.row(0).trim_end(), "Name     │ Size   │ Kind");
}

#[test]
fn a_title_is_cut_shorter_to_make_room_for_the_arrow() {
    let ascending = Some(Sort::default());
    assert_eq!(heading("Name", 8, ascending), "Name ▲  ");
    assert_eq!(heading("Filename", 8, ascending), "Filen… ▲");
    assert_eq!(heading("Filename", 8, None), "Filename");
    assert_eq!(heading("Name", 1, ascending), "…");
}

#[test]
fn a_click_on_a_sortable_title_sorts_by_it_then_flips_it() {
    let sort = state(None);
    let mut h = sorting(27, sort, state(Vec::new()));
    h.click_text("Size");
    assert_eq!(
        sort.get(),
        Some(Sort {
            column: 1,
            descending: false
        })
    );
    assert_eq!(h.document().focused(), Some(table(&mut h)));
    h.click_text("Size");
    assert_eq!(
        sort.get(),
        Some(Sort {
            column: 1,
            descending: true
        })
    );
    h.click_text("Kind");
    assert_eq!(
        sort.get(),
        Some(Sort {
            column: 1,
            descending: true
        })
    );
    h.click_text("Name");
    assert_eq!(sort.get(), Some(Sort::default()));
}

#[test]
fn s_moves_the_sort_through_the_sortable_columns_and_shift_s_flips_it() {
    let (sort, keys) = (state(None), state(Vec::new()));
    let mut h = sorting(27, sort, keys);
    let table = table(&mut h);
    h.focus(table);
    h.press(KeyCode::Char('S'));
    assert_eq!(sort.get(), None);
    assert_eq!(keys.get(), vec![KeyCode::Char('S')]);

    h.press(KeyCode::Char('s'));
    assert_eq!(sort.get(), Some(Sort::default()));
    h.press(KeyCode::Char('s'));
    assert_eq!(sort.get().map(|s| s.column), Some(1));
    h.press(KeyCode::Char('s'));
    assert_eq!(sort.get(), Some(Sort::default()));
    h.press_with(KeyCode::Char('S'), KeyModifiers::SHIFT);
    assert_eq!(
        sort.get(),
        Some(Sort {
            column: 0,
            descending: true
        })
    );
    assert_eq!(keys.get(), vec![KeyCode::Char('S')]);
}

#[test]
fn the_sort_keys_pass_on_without_a_sort() {
    let keys = state(Vec::new());
    let mut h = many(2, keys);
    let table = table(&mut h);
    h.focus(table);
    h.press(KeyCode::Char('s'));
    assert_eq!(keys.get(), vec![KeyCode::Char('s')]);
}

#[test]
fn the_arrow_scrolls_sideways_in_line_with_the_rows() {
    let sort = state(Some(Sort {
        column: 1,
        descending: false,
    }));
    let mut h = sorting(14, sort, state(Vec::new()));
    let (table, body) = (table(&mut h), parts(&mut h).1);
    h.focus(table);
    h.press(KeyCode::Right);
    assert_ne!(h.document().scroll_offset(body).x, 0);
    let lines = |row: String| {
        row.char_indices()
            .filter(|(_, c)| *c == '│')
            .map(|(i, _)| row[..i].chars().count())
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(h.row(0)), lines(h.row(2)));
    assert!(h.row(0).contains('▲'), "{:?}", h.row(0));
}

/// A 50-row table 30 cells wide with its widths kept in `widths`.
fn resizing(widths: Signal<Vec<u16>>, sort: Signal<Option<Sort>>) -> Harness {
    Harness::new(30, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: sortable_columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| format!("{row}:{column}"),
                    selected: state(0),
                    sort: Some(sort),
                    widths: Some(widths),
                    style: style.clone(),
                },
            }
        }
    })
}

/// The columns of the `│` lines in `row`.
fn lines(row: &str) -> Vec<usize> {
    row.chars()
        .enumerate()
        .filter(|(_, c)| *c == '│')
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn dragging_a_line_in_the_header_resizes_the_column_before_it() {
    let widths = state(Vec::new());
    let mut h = resizing(widths, state(None));
    assert_eq!(h.row(0).trim_end(), "Name     │ Size   │ Kind  │");
    assert_eq!(lines(&h.row(0))[0], 9);

    h.drag((9, 0), &[(11, 0), (13, 0)]);
    assert_eq!(widths.get(), vec![12, 6, 6]);
    assert!(
        h.row(0).starts_with("Name         │ Size   │ Kind"),
        "{:?}",
        h.row(0)
    );
    let header = lines(&h.row(0));
    assert_eq!(lines(&h.row(2)), header[..2]);

    h.drag((13, 0), &[(10, 0)]);
    assert_eq!(widths.get(), vec![9, 6, 6]);
}

#[test]
fn a_column_is_not_dragged_narrower_than_three_cells() {
    let widths = state(Vec::new());
    let mut h = resizing(widths, state(None));
    h.drag((9, 0), &[(2, 0), (0, 0)]);
    assert_eq!(widths.get(), vec![3, 6, 6]);
    assert_eq!(h.row(0).trim_end(), "Na… │ Size   │ Kind  │");
}

#[test]
fn the_line_after_the_last_title_resizes_the_last_column() {
    let widths = state(Vec::new());
    let mut h = resizing(widths, state(None));
    let end = *lines(&h.row(0)).last().unwrap() as i32;
    h.drag((end, 0), &[(end + 3, 0)]);
    assert_eq!(widths.get(), vec![8, 6, 9]);
}

#[test]
fn a_resized_column_keeps_room_for_the_sort_arrow() {
    let widths = state(vec![3]);
    let mut h = resizing(
        widths,
        state(Some(Sort {
            column: 0,
            descending: false,
        })),
    );
    assert!(h.row(0).starts_with("… ▲ │"), "{:?}", h.row(0));
}

#[test]
fn without_widths_the_lines_do_not_drag() {
    let mut h = sorting(27, state(None), state(Vec::new()));
    let before = h.row(0);
    assert!(!before.trim_end().ends_with('│'));
    h.drag((9, 0), &[(13, 0)]);
    assert_eq!(h.row(0), before);
}

#[test]
fn rebound_keys_scroll_sideways_and_sort() {
    let (sort, passed) = (state(None), state(Vec::new()));
    let plain = |c| vec![(KeyCode::Char(c), KeyModifiers::empty())];
    let keys = ListKeys {
        scroll_left: plain('h'),
        scroll_right: plain('l'),
        sort_next: plain('o'),
        sort_flip: plain('O'),
        ..ListKeys::default()
    };
    let mut h = Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        let mut columns = sortable_columns();
        columns.extend((0..10).map(|c| Column::new(format!("c{c}"), 4)));
        view! {
            box {
                "test_id": "host",
                on_key_press: move |ev| passed.update(|k| k.push(ev.code)),
                Table {
                    columns: columns.clone(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| format!("{row}:{column}"),
                    selected: state(0),
                    sort: Some(sort),
                    keys: Some(keys.clone()),
                    style: style.clone(),
                },
            }
        }
    });
    let (node, body) = (table(&mut h), parts(&mut h).1);
    h.focus(node);

    h.press(KeyCode::Char('l'));
    assert_eq!(h.document().scroll_offset(body).x, 8);
    h.press(KeyCode::Char('h'));
    assert_eq!(h.document().scroll_offset(body).x, 0);
    h.press(KeyCode::Char('o'));
    assert_eq!(sort.get(), Some(Sort::default()));
    h.press_with(KeyCode::Char('O'), KeyModifiers::SHIFT);
    assert_eq!(sort.get().map(|s| s.descending), Some(true));
    assert_eq!(passed.get(), Vec::new());

    h.press(KeyCode::Right);
    h.press(KeyCode::Char('s'));
    assert_eq!(passed.get(), vec![KeyCode::Right, KeyCode::Char('s')]);
}

#[test]
fn selecting_a_row_appended_in_the_same_batch_scrolls_to_it() {
    let (count, selected) = (state(20), state(0));
    let mut h = Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: count.get(),
                    cell: move |(row, column): (usize, usize)| format!("{row}.{column}"),
                    selected: selected,
                    style: style.clone(),
                },
            }
        }
    });
    selected.set(15);
    assert!(
        body_row(&mut h, 5).starts_with("15.0"),
        "{:?}",
        body_row(&mut h, 5)
    );
    tuidom_ui::batch(|| {
        count.set(21);
        selected.set(20);
    });
    assert!(
        body_row(&mut h, 5).starts_with("20.0"),
        "{:?}",
        body_row(&mut h, 5)
    );
}

fn text_color_at(h: &mut Harness, needle: &str) -> tuidom::style::ResolvedColor {
    let (x, y) = h.find_text(needle).unwrap();
    let doc = h.document();
    let text = doc.node_at(x, y).unwrap();
    doc.resolved_style(text).unwrap().color
}

#[test]
fn a_row_takes_its_tone_until_it_is_selected() {
    let selected = state(0);
    let mut h = Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        view! {
            box {
                Table {
                    columns: columns(),
                    count: 3,
                    cell: move |(row, column): (usize, usize)| format!("r{row}c{column}"),
                    selected: selected,
                    row_tone: move |row: usize| match row {
                        1 => LabelTone::Warning,
                        2 => LabelTone::Muted,
                        _ => LabelTone::Default,
                    },
                    style: style.clone(),
                },
            }
        }
    });
    let dark = crate::theme::Palette::dark();
    let literal = crate::test_support::literal;
    assert_eq!(
        text_color_at(&mut h, "r0c0"),
        literal(&dark.muted_foreground)
    );
    assert_eq!(text_color_at(&mut h, "r1c0"), literal(&dark.warning));
    assert_eq!(text_color_at(&mut h, "r1c1"), literal(&dark.warning));
    assert_eq!(
        text_color_at(&mut h, "r2c0"),
        literal(&dark.muted_foreground)
    );

    selected.set(1);
    assert_eq!(
        text_color_at(&mut h, "r1c0"),
        literal(&dark.muted_foreground)
    );
    assert_eq!(text_color_at(&mut h, "r0c0"), literal(&dark.foreground));
}

/// The dark theme with the plain row fill and ring focus these tests were written against.
fn filled() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            row: RowHighlight::Fill,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

#[test]
fn headings_stay_over_their_columns_under_the_bar() {
    let theme = Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    let mut h = Harness::new(24, 6, move || {
        install_theme(theme.clone());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| match column {
                        0 => format!("file_{row}"),
                        _ => format!("{}", row * 10),
                    },
                    selected: state(0),
                    style: style.clone(),
                },
            }
        }
    });
    assert_eq!(
        h.find_text("Name").unwrap().0,
        h.find_text("file_1").unwrap().0
    );
    assert_eq!(h.find_text("Size").unwrap().0, h.find_text("30").unwrap().0);
    assert_eq!(h.cell(0, 2).unwrap().text, "\u{2503}");
}

#[test]
fn scrolled_fully_right_under_the_bar_the_last_column_shows_whole() {
    let mut h = Harness::new(10, 6, move || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.width(Length::Cells(10));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: 50,
                    cell: move |(row, column): (usize, usize)| match column {
                        0 => format!("file_{row}"),
                        _ => format!("{}", row * 10),
                    },
                    selected: state(0),
                    style: style.clone(),
                },
            }
        }
    });
    let (_, body) = parts(&mut h);
    h.document().scroll_to(body, u16::MAX, 0).unwrap();
    assert!(h.row(4).contains("│ 20"), "{:?}", h.row(4));
    assert!(h.row(0).contains("│ Size"), "{:?}", h.row(0));
}

/// A three-row table `width` cells wide whose last column grows from `min`, its column widths
/// kept in `widths` when given.
fn growing(width: u16, min: u16, widths: Option<Signal<Vec<u16>>>) -> Harness {
    Harness::new(width, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: vec![Column::new("Id", 4), Column::new("Name", min).grow()],
                    count: 3,
                    cell: move |(row, column): (usize, usize)| match column {
                        0 => format!("{row}"),
                        _ => format!("name_{row}_{}", "x".repeat(40)),
                    },
                    selected: state(0),
                    widths: widths,
                    style: style.clone(),
                },
            }
        }
    })
}

fn max_scroll_x(h: &mut Harness) -> u16 {
    let (_, body) = parts(h);
    h.document()
        .node(body)
        .unwrap()
        .layout
        .unwrap()
        .max_scroll_x
}

#[test]
fn a_growing_column_fills_a_wide_table() {
    let mut h = growing(40, 6, None);
    // 4 for the id, 3 for the line, and one cell kept free at the right: 32 for the name, its
    // last the cut's `…`.
    assert_eq!(h.row(2), format!("0    │ name_0_{}…", "x".repeat(24)));
    assert_eq!(h.row(0).trim_end(), "Id   │ Name");
    assert_eq!(max_scroll_x(&mut h), 0);
}

#[test]
fn a_growing_column_is_its_minimum_in_a_narrow_table() {
    let mut h = growing(12, 6, None);
    assert!(max_scroll_x(&mut h) > 0);
    let (_, body) = parts(&mut h);
    h.document().scroll_to(body, u16::MAX, 0).unwrap();
    assert!(h.row(2).contains("│ name_…"), "{:?}", h.row(2));
}

#[test]
fn a_growing_column_shrinks_when_another_is_resized() {
    let widths = state(vec![4, 6]);
    let mut h = growing(40, 6, Some(widths));
    widths.set(vec![10, 6]);
    assert_eq!(h.row(2), format!("0          │ name_0_{}…", "x".repeat(18)));
    // The cell kept free at the right holds the last resize line.
    assert!(h.row(0).ends_with('│'), "{:?}", h.row(0));
    assert_eq!(max_scroll_x(&mut h), 0);
}

/// A three-row table whose first column is spans, `ab` in `--warning` then `cd` in
/// `--success`, longer on row 2, and whose second is `cell`'s text.
fn spanned(selected: Signal<usize>) -> Harness {
    Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        let span = |text: &str, var: &'static str| {
            Span::new(text, SpanStyle::default().color(Color::var(var)))
        };
        view! {
            box {
                Table {
                    columns: columns(),
                    count: 3,
                    cell: move |(row, _): (usize, usize)| format!("r{row}"),
                    cell_spans: move |(row, column): (usize, usize)| match (row, column) {
                        (_, 1) => Vec::new(),
                        (2, _) => vec![span("abcdef", "--warning"), span("ghij", "--success")],
                        _ => vec![span("ab", "--warning"), span("cd", "--success")],
                    },
                    selected: selected,
                    style: style.clone(),
                },
            }
        }
    })
}

fn fg(h: &mut Harness, x: i32, y: i32) -> Option<ScreenColor> {
    h.cell(x, y).unwrap().fg
}

#[test]
fn a_cell_of_spans_draws_each_in_its_colour() {
    let mut h = spanned(state(1));
    let theme = filled();
    let (warning, success) = (shown(&theme, "--warning"), shown(&theme, "--success"));
    assert_eq!(h.row(2).trim_end(), "abcd     │ r0");
    assert_eq!(fg(&mut h, 1, 2), Some(warning));
    assert_eq!(fg(&mut h, 2, 2), Some(success));
}

#[test]
fn the_selected_row_draws_its_spans_in_the_selections_colours() {
    let selected = state(1);
    let mut h = spanned(selected);
    let theme = filled();
    selected.set(0);
    let text = Some(shown(&theme, "--muted-foreground"));
    assert_eq!(fg(&mut h, 0, 2), text);
    assert_eq!(fg(&mut h, 3, 2), text);
    assert_eq!(h.cell(0, 2).unwrap().bg, Some(shown(&theme, "--muted")));
    assert_eq!(fg(&mut h, 0, 3), Some(shown(&theme, "--warning")));
}

#[test]
fn spans_wider_than_their_column_are_cut_short() {
    let mut h = spanned(state(0));
    assert_eq!(h.row(4).trim_end(), "abcdefg… │ r2");
    assert_eq!(fg(&mut h, 6, 4), Some(shown(&filled(), "--success")));
    assert_eq!(fg(&mut h, 7, 4), Some(shown(&filled(), "--success")));
}

/// A table of `count` rows with four in view, counting its calls to `on_reach_end`, two rows
/// from the end.
fn reaching(count: Signal<usize>, selected: Signal<usize>, reached: Signal<usize>) -> Harness {
    Harness::new(24, 6, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(24));
        style.height(Length::Cells(6));
        view! {
            box {
                "test_id": "host",
                Table {
                    columns: columns(),
                    count: count.get(),
                    cell: move |(row, _): (usize, usize)| format!("file_{row}"),
                    selected: selected,
                    on_reach_end: move |_| reached.update(|n| *n += 1),
                    end_within: 2,
                    style: style.clone(),
                },
            }
        }
    })
}

/// The first cell of body row `y`.
fn name_at(h: &mut Harness, y: i32) -> String {
    body_row(h, y)
        .split(' ')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn wheeling_near_the_end_of_the_rows_reaches_it_once() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    h.wheel(2, 3, -13);
    assert_eq!(name_at(&mut h, 2), "file_13");
    assert_eq!(reached.get(), 0);
    h.wheel(2, 3, -1);
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, -1);
    h.wheel(2, 3, -5);
    assert_eq!(name_at(&mut h, 5), "file_19");
    assert_eq!(reached.get(), 1);
}

#[test]
fn rows_scrolled_from_code_reach_the_end_too() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    let (_, body) = parts(&mut h);
    h.document().scroll_to(body, 0, 16).unwrap();
    assert_eq!(name_at(&mut h, 5), "file_19");
    assert_eq!(reached.get(), 1);
}

#[test]
fn more_rows_in_the_table_reach_the_new_end_again() {
    let (count, reached) = (state(20), state(0));
    let mut h = reaching(count, state(0), reached);
    h.wheel(2, 3, -16);
    assert_eq!(reached.get(), 1);
    count.set(30);
    assert_eq!(name_at(&mut h, 5), "file_19");
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, -10);
    assert_eq!(name_at(&mut h, 5), "file_29");
    assert_eq!(reached.get(), 2);
}

#[test]
fn selecting_the_last_row_of_the_table_reaches_the_end() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    let table = table(&mut h);
    h.focus(table);
    h.press(KeyCode::End);
    assert_eq!(name_at(&mut h, 5), "file_19");
    assert_eq!(reached.get(), 1);
}
