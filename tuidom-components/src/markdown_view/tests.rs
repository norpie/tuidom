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
            &"─".repeat(40),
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
    h.scroll(2, 2, -30);
    assert!(h.find_text("bb").is_some());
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
    let mut h = harness("> one two three four five six", 12, 4);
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
