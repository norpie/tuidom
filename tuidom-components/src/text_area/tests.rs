use tuidom::event::KeyCode;
use tuidom::style::{AlignItems, FlexDirection, Length, Style};
use tuidom::{NodeId, NodeKindView};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::fact_line::{Fact, FactLine, FactLineProps};
use crate::label::LabelTone;
use crate::test_support::{literal, shown};
use crate::theme::{FocusMark, Palette, Shape, Surface, Theme, install_theme};

fn bordered() -> Theme {
    Theme {
        shape: Shape {
            field: Surface::Bordered,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

/// A bordered area, `rows` tall, over a focusable box to tab to.
fn harness(value: Signal<String>, rows: u16) -> Harness {
    mount(value, rows, true)
}

fn mount(value: Signal<String>, rows: u16, wrap: bool) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(bordered());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: value,
                    rows: rows,
                    wrap: wrap,
                    placeholder: "Notes".to_string(),
                },
                box { test_id: "after", focusable: true, text("after") },
            }
        }
    })
}

/// The first node of the mounted tree that `test` picks.
fn find(h: &mut Harness, test: impl Fn(&NodeKindView) -> bool) -> NodeId {
    let doc = h.document();
    let mut pending = vec![doc.root()];
    while let Some(node) = pending.pop() {
        let view = doc.get_node(node).unwrap();
        if test(&view.kind) {
            return node;
        }
        pending.extend(view.children);
    }
    panic!("no such node mounted");
}

fn input(h: &mut Harness) -> NodeId {
    find(h, |kind| matches!(kind, NodeKindView::Input { .. }))
}

fn rows(h: &mut Harness, range: std::ops::Range<u16>) -> Vec<String> {
    range.map(|y| h.row(y)).collect()
}

#[test]
fn it_is_rows_tall_with_the_placeholder_at_the_top() {
    let mut h = harness(state(String::new()), 3);
    assert_eq!(
        rows(&mut h, 0..6),
        [
            "╭──────────╮",
            "│ Notes    │",
            "│          │",
            "│          │",
            "╰──────────╯",
            "after",
        ]
    );
    let placeholder = find(
        &mut h,
        |kind| matches!(kind, NodeKindView::Text { content, .. } if &**content == "Notes"),
    );
    assert_eq!(
        h.document().resolved_style(placeholder).unwrap().color,
        literal(&Palette::dark().muted_foreground)
    );
}

#[test]
fn enter_breaks_the_line_and_writes_the_callers_signal() {
    let value = state(String::new());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    h.type_text("two");
    assert_eq!(value.get(), "one\ntwo");
    assert_eq!(h.row(1), "│ one      │");
    assert_eq!(h.row(2), "│ two      │");

    value.set("x\ny\nz".to_string());
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ x        │", "│ y        │", "│ z        │"]
    );
}

#[test]
fn up_and_down_stay_inside_and_tab_leaves() {
    let value = state("one\ntwo".to_string());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::Down);
    h.press(KeyCode::Down);
    assert_eq!(h.document().focused(), Some(input));
    h.press(KeyCode::Up);
    h.press(KeyCode::Up);
    assert_eq!(h.document().focused(), Some(input));

    h.press(KeyCode::Tab);
    let after = h.find_attr("test_id", "after").unwrap();
    assert_eq!(h.document().focused(), Some(after));
}

#[test]
fn more_lines_than_rows_scroll_to_keep_the_cursor_in_view() {
    let value = state(String::new());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    for line in ["a", "b", "c", "d"] {
        h.type_text(line);
        h.press(KeyCode::Enter);
    }
    h.type_text("e");
    // The bar takes the column kept for it, so it covers no text.
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ c      ░ │", "│ d      █ │", "│ e      █ │"]
    );
    assert_eq!(h.row(5), "after");

    for _ in 0..4 {
        h.press(KeyCode::Up);
    }
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ a      █ │", "│ b      █ │", "│ c      ░ │"]
    );
}

#[test]
fn the_wheel_scrolls_the_lines_past_its_rows() {
    let value = state("a\nb\nc\nd\ne".to_string());
    let mut h = harness(value, 3);
    assert_eq!(h.row(1), "│ a      █ │");
    h.scroll(3, 2, -1);
    h.scroll(3, 2, -1);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ c      ░ │", "│ d      █ │", "│ e      █ │"]
    );
    assert_eq!(h.row(5), "after");
}

#[test]
fn a_stretched_area_shows_more_rows_with_its_text_at_the_top() {
    let value = state("top".to_string());
    let mut h = Harness::new(12, 8, move || {
        install_theme(bordered());
        let mut host = Style::new();
        host.height(Length::Cells(7));
        host.width(Length::Percent(100.0));
        view! { box { style: host.clone(), TextArea { value: value, rows: 2 } } }
    });
    assert_eq!(h.row(1), "│ top      │");
    assert_eq!(h.row(5), "│          │");
    assert_eq!(h.row(6), "╰──────────╯");

    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::End);
    for line in ["1", "2", "3", "4"] {
        h.press(KeyCode::Enter);
        h.type_text(line);
    }
    assert_eq!(h.row(1), "│ top      │");
    assert_eq!(h.row(5), "│ 4        │");
}

#[test]
fn it_takes_a_label_and_an_error_like_a_text_input() {
    let mut h = Harness::new(12, 8, || {
        install_theme(bordered());
        let mut host = Style::new();
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: state(String::new()),
                    rows: 2,
                    label: "Notes".to_string(),
                    error: "Too short".to_string(),
                },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "Notes");
    assert_eq!(h.row(1), "╭──────────╮");
    assert_eq!(h.row(4), "╰──────────╯");
    assert_eq!(h.row(5).trim_end(), "Too short");

    h.click_text("Notes");
    let input = input(&mut h);
    assert_eq!(h.document().focused(), Some(input));
}

#[test]
fn a_disabled_area_cannot_be_focused_or_edited() {
    let value = state("x".to_string());
    let mut h = Harness::new(12, 6, move || {
        install_theme(bordered());
        view! { TextArea { value: value, disabled: true } }
    });
    h.click(2, 1);
    h.click(2, 3);
    assert_eq!(h.document().focused(), None);
    h.type_text("y");
    assert_eq!(value.get(), "x");
}

#[test]
fn long_lines_wrap_at_the_areas_width() {
    let value = state("one two three four".to_string());
    let mut h = harness(value, 3);
    let input = input(&mut h);
    h.focus(input);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ one two  │", "│ three    │", "│ four     │"]
    );
    h.press(KeyCode::Up);
    h.press(KeyCode::End);
    h.type_text("!");
    // The space a row breaks after belongs to that row, so End lands past it.
    assert_eq!(value.get(), "one two three !four");
}

#[test]
fn without_wrap_long_lines_scroll_sideways() {
    let value = state("one two three four".to_string());
    let mut h = mount(value, 3, false);
    let input = input(&mut h);
    h.focus(input);
    h.press(KeyCode::End);
    assert_eq!(
        rows(&mut h, 1..4),
        ["│ e four   │", "│          │", "│          │"]
    );
}

#[test]
fn a_focused_flat_area_draws_the_bar_the_full_height_of_its_rows() {
    let theme = Theme {
        shape: Shape {
            focus: FocusMark::Bar,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    let value = state(String::new());
    let mut h = Harness::new(12, 6, {
        let theme = theme.clone();
        move || {
            install_theme(theme.clone());
            let mut host = Style::new();
            host.flex_direction(FlexDirection::Column);
            host.align_items(AlignItems::FlexStart);
            host.width(Length::Percent(100.0));
            view! { box { style: host.clone(), TextArea { value: value, rows: 3 } } }
        }
    });
    let input = input(&mut h);
    assert_eq!(h.cell(0, 1).unwrap().text.trim(), "");
    h.focus(input);
    let ring = Some(shown(&theme, "--ring"));
    for y in 0..4 {
        let cell = h.cell(0, y).unwrap();
        assert_eq!(cell.text, "\u{2503}", "row {y}");
        assert_eq!(cell.fg, ring, "row {y}");
    }
    assert_eq!(h.cell(0, 4).unwrap().text, "\u{2579}");
    assert_eq!(h.cell(0, 4).unwrap().fg, ring);
    let behind = Some(shown(&theme, "--background"));
    for y in 0..5 {
        assert_eq!(h.cell(0, y).unwrap().bg, behind, "row {y}");
    }
    assert_eq!(h.cell(1, 1).unwrap().bg, Some(shown(&theme, "--input")));
    assert_eq!(h.cell(1, 4).unwrap().text, "\u{2580}");
    assert_eq!(h.cell(0, 5).unwrap().text.trim(), "");
}

/// A flat area of `rows` growing to `max_rows`, over a node to read its height from, in a
/// 12 by 10 screen.
fn growing(value: Signal<String>, rows: u16, max_rows: u16) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(Theme::dark());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea { value: value, rows: rows, max_rows: max_rows },
                text("below"),
            }
        }
    })
}

fn row_of(h: &mut Harness, text: &str) -> Option<u16> {
    (0..10).find(|&y| h.row(y).trim() == text)
}

#[test]
fn a_growing_area_follows_its_lines_up_to_max_rows_then_scrolls() {
    let value = state(String::new());
    let mut h = growing(value, 1, 3);
    assert_eq!(row_of(&mut h, "below"), Some(3));
    let input = input(&mut h);
    h.focus(input);
    h.type_text("a");
    assert_eq!(row_of(&mut h, "below"), Some(3));
    h.press(KeyCode::Enter);
    h.type_text("b");
    assert_eq!(row_of(&mut h, "below"), Some(4));
    h.press(KeyCode::Enter);
    h.type_text("c");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    h.press(KeyCode::Enter);
    h.type_text("d");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    assert_eq!(
        rows(&mut h, 1..4),
        ["┃  b     ░", "┃  c     █", "┃  d     █"]
    );

    h.press(KeyCode::Backspace);
    h.press(KeyCode::Backspace);
    assert_eq!(value.get(), "a\nb\nc");
    assert_eq!(row_of(&mut h, "below"), Some(5));
    h.press(KeyCode::Backspace);
    h.press(KeyCode::Backspace);
    assert_eq!(value.get(), "a\nb");
    assert_eq!(row_of(&mut h, "below"), Some(4));
}

#[test]
fn a_growing_area_grows_on_enter_before_anything_is_typed_on_the_new_line() {
    let value = state(String::new());
    let mut h = growing(value, 1, 3);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("a");
    h.press(KeyCode::Enter);
    assert_eq!(row_of(&mut h, "below"), Some(4));
    assert_eq!(h.row(1).trim_end(), "┃  a");
}

#[test]
fn a_growing_area_counts_a_wrapped_line_as_its_rows() {
    let value = state("one two three four".to_string());
    let mut h = growing(value, 1, 5);
    assert_eq!(row_of(&mut h, "below"), Some(5));
}

#[test]
fn an_area_without_max_rows_stays_rows_tall() {
    let value = state("a\nb\nc\nd".to_string());
    let mut h = growing(value, 2, 0);
    assert_eq!(row_of(&mut h, "below"), Some(4));
}

#[test]
fn no_footer_leaves_no_blank_row() {
    let value = state("hi".to_string());
    let mut h = growing(value, 1, 4);
    assert_eq!(row_of(&mut h, "below"), Some(3));
}

fn with_footer(focus: FocusMark) -> Harness {
    let theme = Theme {
        shape: Shape {
            focus,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    Harness::new(12, 8, move || {
        install_theme(theme.clone());
        let mut host = Style::new();
        host.flex_direction(FlexDirection::Column);
        host.align_items(AlignItems::FlexStart);
        host.width(Length::Percent(100.0));
        view! {
            box {
                style: host.clone(),
                TextArea {
                    value: state("hi".to_string()),
                    rows: 1,
                    max_rows: 4,
                    footer: view! { FactLine { facts: vec![Fact::new("Build").tone(LabelTone::Accent)] } },
                },
                text("below"),
            }
        }
    })
}

#[test]
fn a_footer_sits_inside_the_fill_after_a_blank_row() {
    let mut h = with_footer(FocusMark::Ring);
    assert_eq!(h.row(0).trim(), "");
    assert_eq!(h.row(1).trim_end(), " hi");
    assert_eq!(h.row(2).trim(), "");
    assert_eq!(h.row(3).trim_end(), " Build");
    assert_eq!(h.row(4).trim(), "\u{2580}".repeat(12));
    assert_eq!(h.row(5).trim(), "below");
    let fill = Some(shown(&Theme::dark(), "--input"));
    for y in 0..4 {
        for x in 0..12 {
            assert_eq!(h.cell(x, y).unwrap().bg, fill, "({x}, {y})");
        }
    }
}

#[test]
fn a_focused_flat_area_draws_the_bar_down_its_footer_too() {
    let mut h = with_footer(FocusMark::Bar);
    let input = input(&mut h);
    h.focus(input);
    let ring = Some(shown(&Theme::dark(), "--ring"));
    for y in 0..4 {
        let cell = h.cell(0, y).unwrap();
        assert_eq!(cell.text, "\u{2503}", "row {y}");
        assert_eq!(cell.fg, ring, "row {y}");
    }
    assert_eq!(h.row(3).trim_end(), "\u{2503}  Build");
    assert_eq!(h.cell(0, 4).unwrap().text, "\u{2579}");
}

fn submitting(value: Signal<String>, submitted: Signal<u32>, submit_on_enter: bool) -> Harness {
    Harness::new(12, 10, move || {
        install_theme(bordered());
        view! {
            TextArea {
                value: value,
                submit_on_enter: submit_on_enter,
                on_submit: move |_| submitted.update(|n| *n += 1),
            }
        }
    })
}

#[test]
fn plain_enter_submits_a_submitting_area_and_alt_enter_breaks_a_line() {
    let value = state(String::new());
    let submitted = state(0);
    let mut h = submitting(value, submitted, true);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    assert_eq!(submitted.get(), 1);
    assert_eq!(value.get(), "one");

    h.press_with(KeyCode::Enter, tuidom::event::KeyModifiers::ALT);
    h.type_text("two");
    assert_eq!(submitted.get(), 1);
    assert_eq!(value.get(), "one\ntwo");
}

#[test]
fn a_plain_area_breaks_the_line_and_never_submits() {
    let value = state(String::new());
    let submitted = state(0);
    let mut h = submitting(value, submitted, false);
    let input = input(&mut h);
    h.focus(input);
    h.type_text("one");
    h.press(KeyCode::Enter);
    h.type_text("two");
    assert_eq!(value.get(), "one\ntwo");
    assert_eq!(submitted.get(), 0);
}

mod vim_mode {
    use tuidom::event::KeyModifiers;
    use tuidom::style::CursorShape;

    use super::*;
    use crate::modal::{Modal, ModalProps};

    struct Vimmed {
        h: Harness,
        value: Signal<String>,
        mode: Signal<VimMode>,
        submitted: Signal<u32>,
        input: NodeId,
    }

    fn vimmed(text: &str, wrap: bool, submit_on_enter: bool) -> Vimmed {
        let value = state(text.to_string());
        let mode = state(VimMode::Insert);
        let submitted = state(0);
        let mut h = Harness::new(12, 10, move || {
            install_theme(bordered());
            view! {
                box {
                    TextArea {
                        value: value,
                        rows: 4,
                        wrap: wrap,
                        vim: true,
                        vim_mode: mode,
                        submit_on_enter: submit_on_enter,
                        on_submit: move |_| submitted.update(|n| *n += 1),
                    },
                    box { test_id: "after", focusable: true, text("after") },
                }
            }
        });
        let input = input(&mut h);
        h.focus(input);
        h.document().set_input_cursor(input, 0).unwrap();
        Vimmed {
            h,
            value,
            mode,
            submitted,
            input,
        }
    }

    impl Vimmed {
        fn keys(&mut self, keys: &str) {
            for c in keys.chars() {
                match c {
                    '\u{1b}' => self.h.press(KeyCode::Esc),
                    '\r' => self.h.press(KeyCode::Enter),
                    '\u{12}' => self.h.press_with(KeyCode::Char('r'), KeyModifiers::CONTROL),
                    c if c.is_uppercase() => {
                        self.h.press_with(KeyCode::Char(c), KeyModifiers::SHIFT)
                    }
                    c => self.h.press(KeyCode::Char(c)),
                }
            }
        }

        fn cursor(&mut self) -> usize {
            self.h.document().input_cursor(self.input).unwrap()
        }

        fn selection(&mut self) -> Option<std::ops::Range<usize>> {
            self.h.document().input_selection(self.input).unwrap()
        }

        fn shape(&mut self) -> CursorShape {
            self.h
                .document()
                .resolved_style(self.input)
                .unwrap()
                .cursor_shape
        }
    }

    const ESC: &str = "\u{1b}";
    const CR: &str = "\r";
    const CTRL_R: &str = "\u{12}";

    #[test]
    fn it_mounts_in_normal_mode_where_printable_keys_do_not_type() {
        let mut v = vimmed("abc", true, false);
        assert_eq!(v.mode.get(), VimMode::Normal);
        v.keys("zq");
        assert_eq!(v.value.get(), "abc");
        v.keys("Z");
        assert_eq!(v.value.get(), "abc");
        v.keys("x");
        assert_eq!(v.value.get(), "bc");
    }

    #[test]
    fn each_mode_change_shows_in_the_signal() {
        let mut v = vimmed("abc", true, false);
        v.keys("i");
        assert_eq!(v.mode.get(), VimMode::Insert);
        v.keys("xy");
        assert_eq!(v.value.get(), "xyabc");
        v.keys(ESC);
        assert_eq!(v.mode.get(), VimMode::Normal);
        v.keys("v");
        assert_eq!(v.mode.get(), VimMode::Visual);
        v.keys("V");
        assert_eq!(v.mode.get(), VimMode::VisualLine);
        v.keys(ESC);
        assert_eq!(v.mode.get(), VimMode::Normal);
        v.keys("cc");
        assert_eq!(v.mode.get(), VimMode::Insert);
    }

    #[test]
    fn the_app_writing_the_mode_switches_it() {
        let mut v = vimmed("abc", true, false);
        v.mode.set(VimMode::Insert);
        v.h.screen();
        v.keys("X");
        assert_eq!(v.value.get(), "Xabc");
        v.mode.set(VimMode::Normal);
        v.h.screen();
        assert_eq!(v.cursor(), 0);
        v.keys("x");
        assert_eq!(v.value.get(), "abc");
        v.mode.set(VimMode::Visual);
        v.h.screen();
        assert_eq!(v.selection(), Some(0..1));
        v.mode.set(VimMode::Normal);
        v.h.screen();
        assert_eq!(v.selection(), None);
    }

    #[test]
    fn motions_and_operators_take_counts() {
        let mut v = vimmed("one two three four", true, false);
        v.keys("w");
        assert_eq!(v.cursor(), 4);
        v.keys("dw");
        assert_eq!(v.value.get(), "one three four");
        v.keys("2dw");
        assert_eq!(v.value.get(), "one ");
        v.keys("0");
        assert_eq!(v.cursor(), 0);
        v.keys("3l");
        assert_eq!(v.cursor(), 3);
    }

    #[test]
    fn undo_and_redo_span_inserts_and_operators() {
        let mut v = vimmed("one two", true, false);
        v.keys("dw");
        v.keys("iabc");
        v.keys(ESC);
        assert_eq!(v.value.get(), "abctwo");
        v.keys("u");
        assert_eq!(v.value.get(), "two");
        v.keys("u");
        assert_eq!(v.value.get(), "one two");
        v.keys(CTRL_R);
        assert_eq!(v.value.get(), "two");
        v.keys(CTRL_R);
        assert_eq!(v.value.get(), "abctwo");
    }

    #[test]
    fn linewise_yanks_paste_whole_lines() {
        let mut v = vimmed("one\ntwo", true, false);
        v.keys("yyp");
        assert_eq!(v.value.get(), "one\none\ntwo");
        v.keys("ddP");
        assert_eq!(v.value.get(), "one\none\ntwo");
    }

    #[test]
    fn charwise_yanks_paste_after_the_cursor() {
        let mut v = vimmed("ab", true, false);
        v.keys("ylp");
        assert_eq!(v.value.get(), "aab");
        v.keys("P");
        assert_eq!(v.value.get(), "aaab");
    }

    #[test]
    fn visual_modes_select_through_the_input() {
        let mut v = vimmed("one two\nthree", true, false);
        v.keys("vl");
        assert_eq!(v.selection(), Some(0..2));
        v.keys("w");
        assert_eq!(v.selection(), Some(0..5));
        v.keys(ESC);
        v.keys("V");
        assert_eq!(v.selection(), Some(0..8));
        v.keys("d");
        assert_eq!(v.value.get(), "three");
        assert_eq!(v.mode.get(), VimMode::Normal);
    }

    fn modal_with_area(open: Signal<bool>, mode: Signal<VimMode>) -> Harness {
        Harness::new(20, 12, move || {
            install_theme(bordered());
            view! {
                Modal {
                    open: open,
                    TextArea { value: state(String::new()), vim: true, vim_mode: mode },
                }
            }
        })
    }

    #[test]
    fn escape_in_insert_does_not_close_a_modal_but_in_normal_it_does() {
        let (open, mode) = (state(true), state(VimMode::Normal));
        let mut h = modal_with_area(open, mode);
        let input = input(&mut h);
        h.focus(input);
        h.press(KeyCode::Char('i'));
        assert_eq!(mode.get(), VimMode::Insert);
        h.press(KeyCode::Esc);
        assert!(open.get());
        assert_eq!(mode.get(), VimMode::Normal);
        h.press(KeyCode::Esc);
        assert!(!open.get());
    }

    #[test]
    fn tab_still_leaves_the_area() {
        let mut v = vimmed("abc", true, false);
        v.h.press(KeyCode::Tab);
        let after = v.h.find_attr("test_id", "after").unwrap();
        assert_eq!(v.h.document().focused(), Some(after));
    }

    #[test]
    fn enter_submits_in_normal_mode_with_submit_on_enter() {
        let mut v = vimmed("a\nb", true, true);
        v.keys(CR);
        assert_eq!(v.submitted.get(), 1);
        assert_eq!(v.cursor(), 0);
        v.keys("i");
        v.keys(CR);
        assert_eq!(v.submitted.get(), 2);
    }

    #[test]
    fn enter_moves_to_the_next_line_without_submit_on_enter() {
        let mut v = vimmed("a\n  b", true, false);
        v.keys(CR);
        assert_eq!(v.submitted.get(), 0);
        assert_eq!(v.cursor(), 4);
    }

    #[test]
    fn the_cursor_is_a_block_except_in_insert() {
        let mut v = vimmed("abc", true, false);
        assert_eq!(v.shape(), CursorShape::Block);
        v.keys("i");
        v.h.screen();
        assert_eq!(v.shape(), CursorShape::Bar);
        v.keys(ESC);
        v.h.screen();
        assert_eq!(v.shape(), CursorShape::Block);
        v.keys("v");
        v.h.screen();
        assert_eq!(v.shape(), CursorShape::Block);
    }

    #[test]
    fn j_and_dollar_follow_logical_lines_on_a_wrapped_line() {
        let long = "aaaa bbbb cccc dddd";
        let mut v = vimmed(&format!("{long}\nxyz"), true, false);
        v.keys("$");
        assert_eq!(v.cursor(), long.len() - 1);
        v.keys("j");
        assert_eq!(v.cursor(), long.len() + 1 + 2);
        v.keys("k");
        assert_eq!(v.cursor(), long.len() - 1);
    }

    fn base64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// The payloads of the clipboard writes in the next flush, after `keys`.
    fn copied_by(v: &mut Vimmed, keys: &str) -> Vec<String> {
        v.keys(keys);
        v.h.runtime().render_flushed().unwrap();
        String::from_utf8_lossy(v.h.runtime().flush_output())
            .split("\x1b]52;c;")
            .skip(1)
            .filter_map(|rest| rest.split_once('\x07').map(|(p, _)| p.to_string()))
            .collect()
    }

    #[test]
    fn yanks_deletes_and_changes_write_the_clipboard() {
        let mut v = vimmed("one two\nthree\nfour", true, false);
        v.h.runtime().render_flushed().unwrap();
        assert_eq!(copied_by(&mut v, "yw"), [base64(b"one ")]);
        assert_eq!(copied_by(&mut v, "yy"), [base64(b"one two\n")]);
        assert_eq!(copied_by(&mut v, "x"), [base64(b"o")]);
        assert_eq!(copied_by(&mut v, "cw"), [base64(b"ne")]);
        assert_eq!(copied_by(&mut v, "Z\u{1b}"), Vec::<String>::new());
        assert_eq!(copied_by(&mut v, "dd"), [base64(b"Z two\n")]);
        assert_eq!(v.value.get(), "three\nfour");
    }

    #[test]
    fn motions_and_paste_write_nothing() {
        let mut v = vimmed("one two", true, false);
        assert_eq!(copied_by(&mut v, "yw"), [base64(b"one ")]);
        assert!(copied_by(&mut v, "w").is_empty());
        assert!(copied_by(&mut v, "p").is_empty());
        assert!(copied_by(&mut v, "u").is_empty());
    }

    #[test]
    fn the_same_keys_work_with_wrapping_off() {
        let long = "aaaa bbbb cccc dddd";
        let mut v = vimmed(&format!("{long}\nxyz"), false, false);
        v.keys("$");
        assert_eq!(v.cursor(), long.len() - 1);
        v.keys("j");
        assert_eq!(v.cursor(), long.len() + 1 + 2);
        v.keys("ggdw");
        assert_eq!(v.value.get(), "bbbb cccc dddd\nxyz");
    }
}

/// A flat area under the bar focus mark, 3 rows, unfocused, in a 12 by 6 screen.
fn flat_area(bar: BarShown, disabled: bool) -> (Harness, Theme) {
    let theme = Theme {
        shape: Shape {
            focus: FocusMark::Bar,
            ..Shape::default()
        },
        ..Theme::dark()
    };
    let value = state(String::new());
    let h = Harness::new(12, 6, {
        let theme = theme.clone();
        move || {
            install_theme(theme.clone());
            let mut host = Style::new();
            host.flex_direction(FlexDirection::Column);
            host.align_items(AlignItems::FlexStart);
            host.width(Length::Percent(100.0));
            view! {
                box {
                    style: host.clone(),
                    TextArea { value: value, rows: 3, bar: bar, disabled: disabled },
                }
            }
        }
    });
    (h, theme)
}

#[test]
fn an_area_that_always_shows_the_bar_draws_it_unfocused() {
    let (mut h, theme) = flat_area(BarShown::Always, false);
    assert_eq!(h.document().focused(), None);
    let ring = Some(shown(&theme, "--ring"));
    for y in 0..4 {
        let cell = h.cell(0, y).unwrap();
        assert_eq!(cell.text, "\u{2503}", "row {y}");
        assert_eq!(cell.fg, ring, "row {y}");
    }
    assert_eq!(h.cell(0, 4).unwrap().text, "\u{2579}");
    assert_eq!(h.cell(1, 1).unwrap().bg, Some(shown(&theme, "--input")));
    let input = input(&mut h);
    h.focus(input);
    assert_eq!(h.cell(0, 1).unwrap().text, "\u{2503}");
    h.document().blur();
    assert_eq!(h.document().focused(), None);
    assert_eq!(h.cell(0, 1).unwrap().text, "\u{2503}");
}

#[test]
fn an_unfocused_area_draws_no_bar_by_default_or_while_disabled() {
    for (bar, disabled) in [(BarShown::Focused, false), (BarShown::Always, true)] {
        let (mut h, _) = flat_area(bar, disabled);
        for y in 0..5 {
            assert_eq!(h.cell(0, y).unwrap().text.trim(), "", "{bar:?} row {y}");
        }
    }
}
