use tuidom::style::{Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::view;

use super::*;
use crate::theme::{Theme, install_theme};

const SAMPLE: &str = "# Title

Some *emphasis*, **strong** and `code`, then a [link](https://example.com) that wraps.

## Lists

- one
- two
  1. nested
  2. again
- [x] done
- [ ] todo

> A quote
> over two lines.

```rust
fn main() {}
```

---

| Name | Size |
|------|------|
| a    | 1    |
| bb   | 22   |
";

fn harness(source: &'static str, width: u16, height: u16) -> Harness {
    Harness::new(width, height, move || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(height));
        view! { MarkdownView { source: source.to_string(), style: style.clone() } }
    })
}

fn lines(h: &mut Harness) -> Vec<String> {
    h.screen()
        .lines()
        .map(|line| line.trim_end().to_string())
        .collect()
}

#[test]
fn blocks_are_laid_out_in_order_with_a_row_between_them() {
    let mut h = harness(SAMPLE, 40, 40);
    let lines = lines(&mut h);
    assert_eq!(
        lines[..25],
        [
            "Title",
            "",
            "Some emphasis, strong and code, then a",
            "link that wraps.",
            "",
            "Lists",
            "",
            "• one",
            "• two",
            "  1. nested",
            "  2. again",
            "• [x] done",
            "• [ ] todo",
            "",
            "│ A quote over two lines.",
            "",
            " fn main() {}",
            "",
            &"─".repeat(39),
            "",
            "Name  Size",
            "──────────",
            "a     1",
            "bb    22",
            "",
        ]
    );
}

#[test]
fn inline_marks_style_their_text() {
    let mut h = harness(SAMPLE, 40, 40);
    let at = |h: &mut Harness, needle: &str| {
        let (x, y) = h.find_text(needle).unwrap();
        h.cell(x, y).unwrap()
    };
    assert!(at(&mut h, "Title").bold);
    assert!(at(&mut h, "Title").underline);
    assert!(at(&mut h, "emphasis").italic);
    assert!(!at(&mut h, "Some").italic);
    assert!(at(&mut h, "strong").bold);
    assert!(at(&mut h, "link").underline);
    let code = at(&mut h, "code").bg;
    assert_ne!(code, at(&mut h, "Some").bg);
}

#[test]
fn a_document_taller_than_the_view_scrolls() {
    let mut h = harness(SAMPLE, 40, 6);
    assert!(h.find_text("bb").is_none());
    h.wheel(2, 2, -30);
    assert!(h.find_text("bb").is_some());
}

#[test]
fn a_table_keeps_a_cell_joined_by_no_break_spaces_on_one_row() {
    let cases = [
        (
            "| size | notes |\n|---|---|\n| 10\u{a0}000\u{a0}km | some long words here to push |\n",
            "10\u{a0}000\u{a0}km",
        ),
        (
            "| size | notes |\n|---|---|\n| 10\u{2007}000\u{2007}km | some long words here to push |\n",
            "10\u{2007}000\u{2007}km",
        ),
        (
            "| size | notes |\n|---|---|\n| 10\u{202f}000\u{202f}km | some long words here to push |\n",
            "10\u{202f}000\u{202f}km",
        ),
    ];
    for (source, cell) in cases {
        let mut h = harness(source, 24, 12);
        let lines = lines(&mut h);
        assert!(lines.iter().any(|line| line.contains(cell)), "{lines:?}");
    }
}

#[test]
fn a_new_source_is_laid_out_again() {
    let source = tuidom_ui::state("# One".to_string());
    let mut h = Harness::new(20, 4, move || {
        install_theme(Theme::dark());
        view! { MarkdownView { source: source.get() } }
    });
    assert_eq!(h.row(0), "One");
    source.set("Two *words*".to_string());
    assert_eq!(h.row(0), "Two words");
}

#[test]
fn a_quote_wraps_within_the_view() {
    let mut h = harness("> one two three four five six", 13, 4);
    assert_eq!(
        lines(&mut h)[..3],
        ["│ one two", "│ three four", "│ five six"]
    );
}

#[test]
fn struck_text_is_struck_through() {
    let mut h = harness("kept ~~gone~~", 20, 2);
    let (x, y) = h.find_text("gone").unwrap();
    assert!(h.cell(x, y).unwrap().strikethrough);
    let (x, y) = h.find_text("kept").unwrap();
    assert!(!h.cell(x, y).unwrap().strikethrough);
}

fn clicked(
    source: &'static str,
    width: u16,
    height: u16,
) -> (Harness, tuidom_ui::Signal<Vec<String>>) {
    let urls = tuidom_ui::state(Vec::new());
    let h = Harness::new(width, height, move || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.height(Length::Cells(height));
        view! {
            MarkdownView {
                source: source.to_string(),
                on_link: move |url: String| urls.update(|u| u.push(url)),
                style: style.clone(),
            }
        }
    });
    (h, urls)
}

#[test]
fn a_click_on_a_link_reports_where_it_goes() {
    let (mut h, urls) = clicked("see [one](https://one.test) or [two](two.md)", 30, 3);
    h.click_text("two");
    h.click_text("one");
    assert_eq!(urls.get(), ["two.md", "https://one.test"]);
}

#[test]
fn a_click_beside_a_link_reports_nothing() {
    let (mut h, urls) = clicked("see [one](https://one.test)", 30, 3);
    h.click_text("see");
    let (x, y) = h.find_text("one").unwrap();
    h.click(x + 5, y);
    assert!(urls.get().is_empty());
}

#[test]
fn links_work_on_a_wrapped_row_and_in_a_table_cell() {
    let (mut h, urls) = clicked(
        "words before [the link](a)\n\n| x |\n|---|\n| [cell](b) |",
        14,
        8,
    );
    h.click_text("link");
    h.click_text("cell");
    assert_eq!(urls.get(), ["a", "b"]);
}

/// A focusable box, then the view, then another box, each tagged so focus can be checked.
fn tabbed(source: &'static str, height: u16) -> (Harness, tuidom_ui::Signal<Vec<String>>) {
    let urls = tuidom_ui::state(Vec::new());
    let mut h = Harness::new(30, height + 2, move || {
        install_theme(Theme::dark());
        let mut column = Style::new();
        column.flex_direction(tuidom::style::FlexDirection::Column);
        let mut sized = Style::new();
        sized.width(Length::Cells(30));
        sized.height(Length::Cells(height));
        view! {
            box {
                style: column.clone(),
                box { "test_id": "before", focusable: true, text("before") },
                MarkdownView {
                    source: source.to_string(),
                    on_link: move |url: String| urls.update(|u| u.push(url)),
                    style: sized.clone(),
                },
                box { "test_id": "after", focusable: true, text("after") },
            }
        }
    });
    let before = h.find_attr("test_id", "before").unwrap();
    h.focus(before);
    (h, urls)
}

fn marked(h: &mut Harness, label: &str) -> bool {
    let (x, y) = h.find_text(label).unwrap();
    let (px, py) = h.find_text("see").unwrap();
    h.cell(x, y).unwrap().bg != h.cell(px, py).unwrap().bg
}

fn focused_is(h: &mut Harness, id: &str) -> bool {
    let node = h.find_attr("test_id", id).unwrap();
    h.document().focused() == Some(node)
}

const TWO_LINKS: &str = "see [one](https://one.test) or [two](two.md)";

#[test]
fn tab_stops_on_the_view_then_on_each_link_then_moves_on() {
    let (mut h, _) = tabbed(TWO_LINKS, 3);
    h.press(KeyCode::Tab);
    assert!(!focused_is(&mut h, "before"));
    assert!(!marked(&mut h, "one") && !marked(&mut h, "two"));
    h.press(KeyCode::Tab);
    assert!(marked(&mut h, "one") && !marked(&mut h, "two"));
    h.press(KeyCode::Tab);
    assert!(!marked(&mut h, "one") && marked(&mut h, "two"));
    h.press(KeyCode::Tab);
    assert!(focused_is(&mut h, "after"));
    assert!(!marked(&mut h, "two"), "leaving forgets the link");
}

#[test]
fn shift_tab_goes_back_through_the_links_to_the_view_and_out() {
    let (mut h, _) = tabbed(TWO_LINKS, 3);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Tab);
    h.press(KeyCode::BackTab);
    assert!(marked(&mut h, "one"));
    h.press(KeyCode::BackTab);
    assert!(!marked(&mut h, "one"));
    assert!(!focused_is(&mut h, "before"));
    h.press(KeyCode::BackTab);
    assert!(focused_is(&mut h, "before"));
}

#[test]
fn enter_follows_the_link_the_keyboard_is_on() {
    let (mut h, urls) = tabbed(TWO_LINKS, 3);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Enter);
    assert!(urls.get().is_empty(), "no link yet");
    h.press(KeyCode::Tab);
    h.press(KeyCode::Tab);
    h.press(KeyCode::Enter);
    assert_eq!(urls.get(), ["two.md"]);
}

#[test]
fn tab_reaches_every_link_of_a_table_wider_than_the_view() {
    let (mut h, urls) = tabbed(
        "| a | b |\n|---|---|\n| [one](1) | some long words here to push the next link past the edge [two](2) |\n| [three](3) | x |",
        6,
    );
    h.press(KeyCode::Tab);
    for _ in 0..3 {
        h.press(KeyCode::Tab);
        h.press(KeyCode::Enter);
    }
    assert_eq!(urls.get(), ["1", "2", "3"]);
    h.press(KeyCode::Tab);
    assert!(focused_is(&mut h, "after"));
}

#[test]
fn tabbing_to_a_link_below_the_view_scrolls_it_into_view() {
    let (mut h, _) = tabbed("see\n\n1\n\n2\n\n3\n\n4\n\n[far](far.md)", 4);
    assert!(h.find_text("far").is_none());
    h.press(KeyCode::Tab);
    h.press(KeyCode::Tab);
    assert!(h.find_text("far").is_some());
}

/// Row `y` without the scrollbar's column.
fn text_of(h: &mut Harness, y: i32) -> String {
    let width = usize::from(h.runtime().width());
    let row: String = h.row(y).chars().take(width - 1).collect();
    row.trim_end().to_string()
}

#[test]
fn a_long_document_mounts_only_the_rows_in_view() {
    let source: &'static str = Box::leak(
        (0..2000)
            .map(|i| format!("paragraph {i}"))
            .collect::<Vec<_>>()
            .join("\n\n")
            .into_boxed_str(),
    );
    let mut h = harness(source, 30, 10);
    assert_eq!(text_of(&mut h, 0), "paragraph 0");
    assert!(
        h.document().node_count() < 100,
        "{}",
        h.document().node_count()
    );
}

/// A view filling a screen `width` cells wide, with nothing setting its width.
fn filling(source: &'static str, width: u16, height: u16) -> Harness {
    Harness::new(width, height, move || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.height(Length::Cells(height));
        view! { MarkdownView { source: source.to_string(), style: style.clone() } }
    })
}

#[test]
fn a_resize_wraps_the_rows_again() {
    let mut h = filling("one two three four", 21, 4);
    assert_eq!(lines(&mut h)[..2], ["one two three four", ""]);
    h.resize(11, 4);
    assert_eq!(lines(&mut h)[..3], ["one two", "three four", ""]);
}

#[test]
fn the_keys_scroll_the_focused_view() {
    let mut h = filling("a\n\nb\n\nc\n\nd\n\ne\n\nf", 10, 3);
    let view = h.document().node(h.document().root()).unwrap().children[0];
    h.focus(view);
    h.press(KeyCode::Down);
    assert_eq!(text_of(&mut h, 0), "");
    assert_eq!(text_of(&mut h, 1), "b");
    h.press(KeyCode::End);
    assert_eq!(text_of(&mut h, 2), "f");
    h.press(KeyCode::Home);
    assert_eq!(text_of(&mut h, 0), "a");
}
