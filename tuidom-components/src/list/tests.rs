use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{Length, ResolvedColor, Style};
use tuidom::{Document, NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, text, view};

use super::*;
use crate::test_support::{literal, shown};
use crate::theme::{FocusMark, Palette, RowHighlight, Shape, Theme, install_theme};

fn sized(height: u16) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(12));
    style.height(Length::Cells(height));
    style
}

/// A focusable box above a five-row list of `count` items, recording activations.
fn harness(count: usize, selected: Signal<usize>, activated: Signal<Vec<usize>>) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(filled());
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: count,
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    on_activate: move |i| activated.update(|a| a.push(i)),
                    style: sized(5),
                },
            }
        }
    })
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(tuidom::style::FlexDirection::Column);
    style
}

/// The list's focusable frame, below the box above it.
fn list(h: &mut Harness) -> NodeId {
    let above = h.find_attr("test_id", "above").unwrap();
    let doc = h.document();
    let column = doc.node(above).unwrap().parent.unwrap();
    doc.node(column).unwrap().children[1]
}

fn focus_list(h: &mut Harness) {
    let list = list(h);
    h.focus(list);
}

/// The row box drawing `label`.
fn row(h: &mut Harness, label: &str) -> NodeId {
    let (x, y) = h.find_text(label).unwrap();
    let doc = h.document();
    let text = doc.node_at(x, y).unwrap();
    doc.node(text).unwrap().parent.unwrap()
}

/// Row `y` without the scrollbar in the last column.
fn text_at(h: &mut Harness, y: i32) -> String {
    let row: String = h.row(y).chars().take(11).collect();
    row.trim_end().to_string()
}

fn fill(h: &mut Harness, label: &str) -> Option<ResolvedColor> {
    let row = row(h, label);
    h.document().resolved_style(row).unwrap().background
}

#[test]
fn only_the_rows_in_view_exist() {
    let mut h = harness(10_000, state(0), state(Vec::new()));
    assert_eq!(text_at(&mut h, 1), "item 0");
    assert_eq!(text_at(&mut h, 5), "item 4");
    assert!(h.find_text("item 40").is_none());
    let list = list(&mut h);
    let doc = h.document();
    let rows = doc.children(doc.children(doc.children(list)[0])[0]);
    assert!(rows.len() < 20, "{} children", rows.len());
}

#[test]
fn the_selected_row_is_in_the_accent_while_focused_and_muted_otherwise() {
    let mut h = harness(20, state(1), state(Vec::new()));
    let dark = Palette::dark();
    assert_eq!(fill(&mut h, "item 1"), Some(literal(&dark.muted)));
    assert_eq!(fill(&mut h, "item 0"), None);

    assert_eq!(
        text_color(&mut h, "item 1"),
        literal(&dark.muted_foreground)
    );

    focus_list(&mut h);
    assert_eq!(fill(&mut h, "item 1"), Some(literal(&dark.accent)));
    assert_eq!(
        text_color(&mut h, "item 1"),
        literal(&dark.accent_foreground)
    );
}

fn text_color(h: &mut Harness, label: &str) -> ResolvedColor {
    let (x, y) = h.find_text(label).unwrap();
    let doc = h.document();
    let text = doc.node_at(x, y).unwrap();
    doc.resolved_style(text).unwrap().color
}

#[test]
fn moving_the_selection_off_screen_scrolls_just_far_enough() {
    let selected = state(0);
    let mut h = harness(20, selected, state(Vec::new()));
    focus_list(&mut h);
    for _ in 0..6 {
        h.press(KeyCode::Down);
    }
    assert_eq!(selected.get(), 6);
    assert_eq!(text_at(&mut h, 1), "item 2");
    assert_eq!(text_at(&mut h, 5), "item 6");

    h.press(KeyCode::PageDown);
    assert_eq!(selected.get(), 11);
    assert_eq!(text_at(&mut h, 5), "item 11");

    h.press(KeyCode::End);
    assert_eq!(selected.get(), 19);
    assert_eq!(text_at(&mut h, 5), "item 19");

    h.press(KeyCode::PageUp);
    assert_eq!(selected.get(), 14);
    assert_eq!(text_at(&mut h, 1), "item 14");

    h.press(KeyCode::Home);
    assert_eq!(selected.get(), 0);
    assert_eq!(text_at(&mut h, 1), "item 0");
}

#[test]
fn up_on_the_first_row_moves_focus_on() {
    let selected = state(0);
    let mut h = harness(20, selected, state(Vec::new()));
    focus_list(&mut h);
    h.press(KeyCode::Up);
    assert_eq!(selected.get(), 0);
    let above = h.find_attr("test_id", "above").unwrap();
    assert_eq!(h.document().focused(), Some(above));
}

#[test]
fn enter_activates_the_selection_and_a_click_selects_and_focuses() {
    let (selected, activated) = (state(0), state(Vec::new()));
    let mut h = harness(20, selected, activated);
    h.click_text("item 3");
    assert_eq!(selected.get(), 3);
    assert_eq!(h.document().focused(), Some(list(&mut h)));
    assert!(activated.get().is_empty());
    h.press(KeyCode::Enter);
    assert_eq!(activated.get(), vec![3]);
}

#[test]
fn a_right_press_selects_and_focuses_without_activating() {
    let (selected, activated) = (state(0), state(Vec::new()));
    let mut h = harness(20, selected, activated);
    let (x, y) = h.find_text("item 3").unwrap();
    h.right_click(x, y);
    assert_eq!(selected.get(), 3);
    assert_eq!(h.document().focused(), Some(list(&mut h)));
    assert!(activated.get().is_empty());
}

#[test]
fn taller_rows_page_by_how_many_fit() {
    let selected = state(0);
    let mut h = Harness::new(12, 6, move || {
        install_theme(filled());
        view! {
            box {
                "test_id": "host",
                List {
                    count: 20,
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    row_height: 2,
                    style: sized(6),
                },
            }
        }
    });
    assert_eq!(text_at(&mut h, 2), "item 1");
    let host = h.find_attr("test_id", "host").unwrap();
    let list = h.document().children(host)[0];
    h.focus(list);
    h.press(KeyCode::PageDown);
    assert_eq!(selected.get(), 3);
}

#[test]
fn growing_in_a_bounded_column_stays_inside_it() {
    let selected = state(0);
    let mut h = Harness::new(12, 8, move || {
        install_theme(filled());
        let mut host = column();
        host.width(Length::Percent(100.0));
        host.height(Length::Cells(4));
        let mut grow = Style::new();
        grow.flex_grow(1.0);
        view! {
            box {
                style: host.clone(),
                List {
                    count: 10_000,
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    style: grow.clone(),
                },
            }
        }
    });
    assert_eq!(text_at(&mut h, 3), "item 3");
    assert_eq!(h.row(4), "");
}

#[test]
fn a_list_nothing_bounds_mounts_only_the_rows_on_screen() {
    let mut h = Harness::new(12, 8, move || {
        install_theme(filled());
        let mut screen = column();
        screen.height(Length::Percent(100.0));
        let mut section = column();
        section.flex_grow(1.0);
        let mut grow = Style::new();
        grow.flex_grow(1.0);
        // The row floors at the list's content, so the list is as tall as all its rows.
        view! {
            box {
                style: screen.clone(),
                box {
                    style: section.clone(),
                    box {
                        List {
                            count: 100_000,
                            selected: state(0),
                            render: move |i| text(format!("item {i}")).into(),
                            style: grow.clone(),
                        },
                    },
                },
            }
        }
    });
    assert_eq!(text_at(&mut h, 7), "item 7");
    let doc = h.document();
    let items = mounted_items(doc, doc.root());
    assert!(items < 20, "{items} rows mounted");
}

fn mounted_items(doc: &Document, node: NodeId) -> usize {
    let Some(view) = doc.node(node) else {
        return 0;
    };
    let own =
        matches!(&view.kind, NodeKindView::Text { content, .. } if content.starts_with("item "));
    usize::from(own)
        + view
            .children
            .iter()
            .map(|&child| mounted_items(doc, child))
            .sum::<usize>()
}

/// A five-row list of eight items under a box counting the Escapes that reach it.
fn marking(
    selected: Signal<usize>,
    marked: Signal<HashSet<usize>>,
    escapes: Signal<u32>,
) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(filled());
        view! {
            box {
                style: column(),
                on_key_press: move |ev| {
                    if ev.code == KeyCode::Esc {
                        escapes.update(|n| *n += 1);
                    }
                },
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: 8,
                    selected: selected,
                    marked: Some(marked),
                    render: move |i| text(format!("item {i}")).into(),
                    style: sized(5),
                },
            }
        }
    })
}

fn set(items: &[usize]) -> HashSet<usize> {
    items.iter().copied().collect()
}

#[test]
fn space_marks_and_unmarks_the_selected_row_in_its_gutter() {
    let marked = state(HashSet::new());
    let mut h = marking(state(1), marked, state(0));
    focus_list(&mut h);
    assert_eq!(text_at(&mut h, 2), "  item 1");
    h.press(KeyCode::Char(' '));
    assert_eq!(marked.get(), set(&[1]));
    assert_eq!(text_at(&mut h, 2), "✓ item 1");
    assert_eq!(text_at(&mut h, 1), "  item 0");
    h.press(KeyCode::Char(' '));
    assert!(marked.get().is_empty());
}

#[test]
fn shift_moves_mark_the_rows_from_where_the_run_started() {
    let marked = state(HashSet::new());
    let mut h = marking(state(0), marked, state(0));
    focus_list(&mut h);
    h.press(KeyCode::Char(' '));
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    h.press_with(KeyCode::Down, KeyModifiers::SHIFT);
    h.press_with(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), set(&[0, 2, 3, 4]));

    // Shrinking the range unmarks what it leaves, but not what was marked before the run.
    h.press_with(KeyCode::Up, KeyModifiers::SHIFT);
    h.press_with(KeyCode::Up, KeyModifiers::SHIFT);
    h.press_with(KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), set(&[0, 1, 2]));

    // A plain move ends the run, and the next starts from where the cursor is.
    h.press(KeyCode::End);
    h.press_with(KeyCode::Up, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), set(&[0, 1, 2, 6, 7]));
}

#[test]
fn ctrl_a_marks_every_row_and_escape_clears_them_before_it_passes_on() {
    let (marked, escapes) = (state(HashSet::new()), state(0));
    let mut h = marking(state(0), marked, escapes);
    focus_list(&mut h);
    h.press_with(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(marked.get(), (0..8).collect());
    h.press(KeyCode::Esc);
    assert!(marked.get().is_empty());
    assert_eq!(escapes.get(), 0);
    h.press(KeyCode::Esc);
    assert_eq!(escapes.get(), 1);
}

#[test]
fn ctrl_click_marks_a_row_shift_click_marks_up_to_it_and_a_click_leaves_them() {
    let (selected, marked) = (state(0), state(HashSet::new()));
    let mut h = marking(selected, marked, state(0));
    h.click_with(4, 3, KeyModifiers::CONTROL);
    assert_eq!(marked.get(), set(&[2]));
    assert_eq!(selected.get(), 2);

    h.click_with(4, 5, KeyModifiers::SHIFT);
    assert_eq!(marked.get(), set(&[2, 3, 4]));
    assert_eq!(selected.get(), 4);

    h.click(4, 1);
    assert_eq!(marked.get(), set(&[2, 3, 4]));
    assert_eq!(selected.get(), 0);
    h.click_with(4, 3, KeyModifiers::CONTROL);
    assert_eq!(marked.get(), set(&[3, 4]));
}

fn vim() -> ListKeys {
    let plain = |c| vec![(KeyCode::Char(c), KeyModifiers::empty())];
    ListKeys {
        up: plain('k'),
        down: plain('j'),
        first: plain('g'),
        last: plain('G'),
        half_page_up: vec![(KeyCode::Char('u'), KeyModifiers::CONTROL)],
        half_page_down: vec![(KeyCode::Char('d'), KeyModifiers::CONTROL)],
        ..ListKeys::default()
    }
}

/// A twenty-row list under a box above it, given `provided` keys by context and `keys` as its
/// prop.
fn keyed(selected: Signal<usize>, provided: Option<ListKeys>, keys: Option<ListKeys>) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(filled());
        if let Some(provided) = provided.clone() {
            tuidom_ui::provide_context(provided);
        }
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: 20,
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    keys: keys.clone(),
                    style: sized(5),
                },
            }
        }
    })
}

#[test]
fn provided_keys_move_the_selection_in_place_of_the_defaults() {
    let selected = state(0);
    let mut h = keyed(selected, Some(vim()), None);
    focus_list(&mut h);
    h.press(KeyCode::Char('j'));
    h.press(KeyCode::Char('j'));
    assert_eq!(selected.get(), 2);
    h.press_with(KeyCode::Char('d'), KeyModifiers::CONTROL);
    assert_eq!(selected.get(), 4);
    h.press_with(KeyCode::Char('G'), KeyModifiers::SHIFT);
    assert_eq!(selected.get(), 19);
    assert_eq!(text_at(&mut h, 5), "item 19");
    h.press_with(KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!(selected.get(), 17);
    h.press(KeyCode::Char('g'));
    assert_eq!(selected.get(), 0);
    h.press(KeyCode::Down);
    assert_eq!(selected.get(), 0);

    // At the first row the move is left unhandled, so a `k` bound to focus too moves it on.
    h.document().set_focus_keys(tuidom::event::FocusKeys {
        up: vec![(KeyCode::Char('k'), KeyModifiers::empty())],
        ..Default::default()
    });
    h.press(KeyCode::Char('k'));
    let above = h.find_attr("test_id", "above").unwrap();
    assert_eq!(h.document().focused(), Some(above));
}

#[test]
fn a_keys_prop_wins_over_provided_keys() {
    let selected = state(0);
    let keys = ListKeys {
        down: vec![(KeyCode::Char('n'), KeyModifiers::empty())],
        ..ListKeys::default()
    };
    let mut h = keyed(selected, Some(vim()), Some(keys));
    focus_list(&mut h);
    h.press(KeyCode::Char('j'));
    assert_eq!(selected.get(), 0);
    h.press(KeyCode::Char('n'));
    assert_eq!(selected.get(), 1);
}

/// A list of `count` rows under a box above it, the count read from the signal.
fn growing(count: Signal<usize>, selected: Signal<usize>) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(filled());
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: count.get(),
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    style: sized(5),
                },
            }
        }
    })
}

#[test]
fn a_selection_the_app_writes_scrolls_into_view() {
    let selected = state(0);
    let mut h = harness(50, selected, state(Vec::new()));
    selected.set(30);
    assert_eq!(text_at(&mut h, 5), "item 30");
    selected.set(3);
    assert_eq!(text_at(&mut h, 1), "item 3");
}

#[test]
fn selecting_a_row_appended_in_the_same_batch_scrolls_to_it() {
    let (count, selected) = (state(20), state(0));
    let mut h = growing(count, selected);
    assert_eq!(text_at(&mut h, 1), "item 0");
    tuidom_ui::batch(|| {
        count.set(21);
        selected.set(20);
    });
    assert_eq!(text_at(&mut h, 5), "item 20");
}

#[test]
fn rows_arriving_later_leave_a_scrolled_view_alone() {
    let (count, selected) = (state(20), state(0));
    let mut h = growing(count, selected);
    h.wheel(2, 3, -4);
    assert_eq!(text_at(&mut h, 1), "item 4");
    count.set(30);
    assert_eq!(text_at(&mut h, 1), "item 4");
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

/// The list under the default shape, which marks the selected row with the bar.
fn barred(selected: Signal<usize>) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(Theme::dark());
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: 20,
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    style: sized(5),
                },
            }
        }
    })
}

#[test]
fn the_selected_row_draws_the_bar_and_the_fill_and_the_text_does_not_move() {
    let theme = Theme::dark();
    let selected = state(1);
    let mut h = barred(selected);
    focus_list(&mut h);
    let (x, y) = h.find_text("item 1").unwrap();
    assert_eq!(x, 1);
    let bar = h.cell(0, y).unwrap();
    assert_eq!(bar.text, "\u{2503}");
    assert_eq!(bar.fg, Some(shown(&theme, "--primary")));
    assert_eq!(bar.bg, Some(shown(&theme, "--background")));
    assert_eq!(h.cell(5, y).unwrap().bg, Some(shown(&theme, "--accent")));
    assert_eq!(h.cell(0, y - 1).unwrap().text.trim(), "");

    selected.set(3);
    assert_eq!(h.find_text("item 1"), Some((1, y)));
    assert_eq!(h.find_text("item 3"), Some((1, y + 2)));
    assert_eq!(h.cell(0, y).unwrap().text.trim(), "");
    assert_eq!(h.cell(0, y + 2).unwrap().text, "\u{2503}");
}

#[test]
fn an_unfocused_list_draws_the_bar_muted_beside_the_fill() {
    let theme = Theme::dark();
    let mut h = barred(state(1));
    let (_, y) = h.find_text("item 1").unwrap();
    let bar = h.cell(0, y).unwrap();
    assert_eq!(bar.text, "\u{2503}");
    assert_eq!(bar.fg, Some(shown(&theme, "--muted-foreground")));
    assert_eq!(bar.bg, Some(shown(&theme, "--background")));
}

/// A five-row list of `count` items counting its calls to `on_reach_end`, two rows from the end.
fn reaching(count: Signal<usize>, selected: Signal<usize>, reached: Signal<usize>) -> Harness {
    Harness::new(12, 6, move || {
        install_theme(filled());
        view! {
            box {
                style: column(),
                box { "test_id": "above", focusable: true, text("above") },
                List {
                    count: count.get(),
                    selected: selected,
                    render: move |i| text(format!("item {i}")).into(),
                    on_reach_end: move |_| reached.update(|n| *n += 1),
                    end_within: 2,
                    style: sized(5),
                },
            }
        }
    })
}

#[test]
fn wheeling_near_the_end_reaches_it_once() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    h.wheel(2, 3, -12);
    assert_eq!(text_at(&mut h, 1), "item 12");
    assert_eq!(reached.get(), 0);
    h.wheel(2, 3, -1);
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, -1);
    h.wheel(2, 3, -5);
    assert_eq!(text_at(&mut h, 5), "item 19");
    assert_eq!(reached.get(), 1);
}

#[test]
fn leaving_the_end_and_coming_back_reaches_it_again() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    h.wheel(2, 3, -15);
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, 1);
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, 5);
    h.wheel(2, 3, -5);
    assert_eq!(reached.get(), 2);
}

#[test]
fn more_rows_reach_the_new_end_again() {
    let (count, reached) = (state(20), state(0));
    let mut h = reaching(count, state(0), reached);
    h.wheel(2, 3, -15);
    assert_eq!(reached.get(), 1);
    count.set(30);
    assert_eq!(text_at(&mut h, 5), "item 19");
    assert_eq!(reached.get(), 1);
    h.wheel(2, 3, -10);
    assert_eq!(text_at(&mut h, 5), "item 29");
    assert_eq!(reached.get(), 2);
}

#[test]
fn selecting_the_last_row_reaches_the_end() {
    let reached = state(0);
    let mut h = reaching(state(20), state(0), reached);
    focus_list(&mut h);
    h.press(KeyCode::End);
    assert_eq!(text_at(&mut h, 5), "item 19");
    assert_eq!(reached.get(), 1);
}

#[test]
fn a_scrolled_list_keeps_its_offset_when_the_theme_is_switched() {
    let slot: Arc<Mutex<Option<Signal<Theme>>>> = Arc::default();
    let handle = Arc::clone(&slot);
    let mut h = Harness::new(12, 5, move || {
        *handle.lock().unwrap() = Some(install_theme(Theme::dark()));
        view! {
            List {
                count: 100,
                selected: state(0),
                render: |i| text(format!("item {i}")).into(),
                style: sized(5),
            }
        }
    });
    let theme = slot.lock().unwrap().unwrap();
    let container = |h: &mut Harness| {
        let doc = h.document();
        let frame = doc.children(doc.root())[0];
        doc.children(frame)[0]
    };
    let scrolled = container(&mut h);
    h.document().scroll_to(scrolled, 0, 40).unwrap();
    assert!(h.row(0).contains("item 40"), "{:?}", h.row(0));
    let dark = h.cell(0, 0).unwrap().bg;

    theme.set(Theme::light());
    assert!(h.row(0).contains("item 40"), "{:?}", h.row(0));
    assert_eq!(container(&mut h), scrolled);
    assert_eq!(h.document().scroll_offset(scrolled).y, 40);
    assert_ne!(h.cell(0, 0).unwrap().bg, dark);
}

#[test]
fn a_list_shorter_than_its_view_reaches_the_end_once_laid_out_and_an_empty_one_never() {
    let (count, reached) = (state(3), state(0));
    let mut h = reaching(count, state(0), reached);
    assert_eq!(text_at(&mut h, 3), "item 2");
    assert_eq!(reached.get(), 1);
    count.set(0);
    h.screen();
    assert_eq!(reached.get(), 1);
}
