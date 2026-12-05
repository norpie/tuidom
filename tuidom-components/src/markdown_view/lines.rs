use std::ops::Range;

use tuidom::spans::{Span, SpanStyle, wrap};
use tuidom::style::Color;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::parse::{Block, Inline, Item, parse};

/// One row of Markdown laid out by [`markdown_lines`]: its text as spans, and the links in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkdownLine {
    /// The row's text, each piece in its style, colored with palette variables.
    pub spans: Vec<Span>,
    /// The links on the row, in the order they appear.
    pub links: Vec<LineLink>,
}

/// A link on a [`MarkdownLine`], or the part of one on that line when it wraps.
#[derive(Debug, Clone, PartialEq)]
pub struct LineLink {
    /// The link's bytes in the line's spans joined.
    pub range: Range<usize>,
    /// Where the link goes, as written in the source.
    pub url: String,
    /// The link's place among the document's links, from 0, the same on every line it wraps over.
    pub index: usize,
}

impl MarkdownLine {
    /// The spans' text joined.
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// Where the link holding byte `offset` of the line's text goes, if one does.
    pub fn link_at(&self, offset: usize) -> Option<&LineLink> {
        self.links.iter().find(|link| link.range.contains(&offset))
    }
}

/// `source` as Markdown, laid out as the rows it takes at `width` cells, for drawing through a
/// viewport the app keeps itself, such as a transcript of messages.
///
/// The rows look as a [`MarkdownView`](crate::MarkdownView) draws the same source: headings bold,
/// the first two levels in `--primary`, paragraphs wrapped as a wrapping Text node wraps them,
/// with the same inline marks; code blocks on `--muted` across the width, cut at its edge rather
/// than wrapped; a `│` in `--border` before each row of a quote; list items behind their `•` or
/// number, with further rows indented under it; a rule of `─` across the width; and tables with
/// their columns as wide as their widest cell, each row cut at the edge. Blocks are an empty row
/// apart. Colors are palette variables, so the rows follow the theme of the node they are drawn
/// in.
///
/// A row can run past `width` where it breaks after whitespace, as a wrapping node's row does;
/// that whitespace is the row's last.
pub fn markdown_lines(source: &str, width: u16) -> Vec<MarkdownLine> {
    column(&parse(source).blocks, width.max(1), true)
}

/// `blocks` one under the other, an empty row apart where `spaced`.
fn column(blocks: &[Block], width: u16, spaced: bool) -> Vec<MarkdownLine> {
    let mut lines = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if spaced && i > 0 {
            lines.push(MarkdownLine::default());
        }
        lines.extend(self::block(block, width));
    }
    lines
}

fn block(block: &Block, width: u16) -> Vec<MarkdownLine> {
    match block {
        Block::Heading { level, text } => wrapped(text, &heading(*level), width),
        Block::Paragraph(text) => wrapped(text, &SpanStyle::default(), width),
        Block::Code(code) => code
            .split('\n')
            .map(|line| code_line(line, width))
            .collect(),
        Block::Quote(blocks) => {
            let inner = column(blocks, width.saturating_sub(2).max(1), true);
            let bar = Span::new("│ ", border());
            inner
                .into_iter()
                .map(|line| prefixed(bar.clone(), line))
                .collect()
        }
        Block::List { start, items } => list(*start, items, width),
        Block::Rule => vec![MarkdownLine {
            spans: vec![Span::new("─".repeat(usize::from(width)), border())],
            links: Vec::new(),
        }],
        Block::Table { header, rows } => table(header, rows, width),
    }
}

/// `text` in `base` under its own marks, wrapped to `width`, with its links cut to each row.
fn wrapped(text: &Inline, base: &SpanStyle, width: u16) -> Vec<MarkdownLine> {
    let spans: Vec<Span> = text
        .spans
        .iter()
        .map(|span| Span::new(span.text.clone(), over(&span.style, base)))
        .collect();
    let content: String = spans.iter().map(|span| span.text.as_str()).collect();
    let mut at = 0;
    wrap(&spans, width)
        .into_iter()
        .map(|row| {
            let joined: String = row.iter().map(|span| span.text.as_str()).collect();
            // A row ending its line is followed in the content by the line break it dropped.
            while !content[at..].starts_with(joined.as_str()) && at < content.len() {
                at += content[at..].chars().next().map_or(1, char::len_utf8);
            }
            let range = at..at + joined.len();
            at = range.end;
            MarkdownLine {
                links: links_in(text, &range),
                spans: row,
            }
        })
        .collect()
}

/// The parts of `text`'s links within the bytes `range` of it, relative to the range's start.
fn links_in(text: &Inline, range: &Range<usize>) -> Vec<LineLink> {
    text.links
        .iter()
        .filter(|link| link.range.start < range.end && link.range.end > range.start)
        .map(|link| LineLink {
            range: link.range.start.max(range.start) - range.start
                ..link.range.end.min(range.end) - range.start,
            url: link.url.clone(),
            index: link.index,
        })
        .collect()
}

/// `style` with what it leaves unset taken from `base`.
fn over(style: &SpanStyle, base: &SpanStyle) -> SpanStyle {
    SpanStyle {
        color: style.color.clone().or_else(|| base.color.clone()),
        background: style.background.clone().or_else(|| base.background.clone()),
        bold: style.bold || base.bold,
        italic: style.italic || base.italic,
        underline: style.underline || base.underline,
        strikethrough: style.strikethrough || base.strikethrough,
        dim: style.dim || base.dim,
    }
}

/// `line` after `prefix`, its links moved past it.
fn prefixed(prefix: Span, mut line: MarkdownLine) -> MarkdownLine {
    let shift = prefix.text.len();
    for link in &mut line.links {
        link.range = link.range.start + shift..link.range.end + shift;
    }
    line.spans.insert(0, prefix);
    line
}

/// A row of a code block: a cell of padding each side, filled across `width`.
fn code_line(line: &str, width: u16) -> MarkdownLine {
    let width = usize::from(width);
    let mut text = String::from(" ");
    text.push_str(&cut_str(line, width.saturating_sub(2)));
    let used = text.width();
    text.push_str(&" ".repeat(width.saturating_sub(used)));
    let style = SpanStyle::default()
        .color(Color::var("--foreground"))
        .background(Color::var("--muted"));
    MarkdownLine {
        spans: vec![Span::new(text, style)],
        links: Vec::new(),
    }
}

fn list(start: Option<u64>, items: &[Item], width: u16) -> Vec<MarkdownLine> {
    let markers: Vec<String> = (0..items.len())
        .map(|i| match start {
            Some(first) => format!("{}.", first + i as u64),
            None => "•".to_string(),
        })
        .collect();
    let widest = markers.iter().map(|m| m.width()).max().unwrap_or(1);
    let mut lines = Vec::new();
    for (item, marker) in items.iter().zip(markers) {
        let task = match item.task {
            Some(true) => "[x] ",
            Some(false) => "[ ] ",
            None => "",
        };
        let marker = format!("{marker:>widest$} {task}");
        let indent = marker.width();
        let inner_width = u16::try_from(usize::from(width).saturating_sub(indent))
            .unwrap_or(u16::MAX)
            .max(1);
        let mut inner = column(&item.blocks, inner_width, false);
        if inner.is_empty() {
            inner.push(MarkdownLine::default());
        }
        let style = SpanStyle::default().color(Color::var("--muted-foreground"));
        for (i, line) in inner.into_iter().enumerate() {
            let prefix = if i == 0 {
                Span::new(marker.clone(), style.clone())
            } else {
                Span::plain(" ".repeat(indent))
            };
            lines.push(prefixed(prefix, line));
        }
    }
    lines
}

fn table(header: &[Inline], rows: &[Vec<Inline>], width: u16) -> Vec<MarkdownLine> {
    let columns = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut widths = vec![0_usize; columns];
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell_width(cell));
        }
    }
    let total = widths.iter().sum::<usize>() + 2 * columns.saturating_sub(1);
    let width = usize::from(width);
    let mut lines = vec![table_row(header, &widths, true, width)];
    lines.push(MarkdownLine {
        spans: vec![Span::new("─".repeat(total.min(width)), border())],
        links: Vec::new(),
    });
    lines.extend(rows.iter().map(|row| table_row(row, &widths, false, width)));
    lines
}

/// One row of a table, each cell padded to its column, cut at `width`.
fn table_row(cells: &[Inline], widths: &[usize], header: bool, width: usize) -> MarkdownLine {
    let base = if header {
        SpanStyle::default().bold()
    } else {
        SpanStyle::default()
    };
    let mut line = MarkdownLine::default();
    let mut at = 0;
    for (i, &column) in widths.iter().enumerate() {
        if i > 0 {
            line.spans.push(Span::plain("  "));
            at += 2;
        }
        let empty = Inline::default();
        let cell = cells.get(i).unwrap_or(&empty);
        for span in &cell.spans {
            line.spans
                .push(Span::new(span.text.clone(), over(&span.style, &base)));
        }
        let len: usize = cell.spans.iter().map(|span| span.text.len()).sum();
        line.links
            .extend(links_in(cell, &(0..len)).into_iter().map(|mut link| {
                link.range = link.range.start + at..link.range.end + at;
                link
            }));
        at += len;
        let pad = column.saturating_sub(cell_width(cell));
        if pad > 0 && i + 1 < widths.len() {
            line.spans.push(Span::plain(" ".repeat(pad)));
            at += pad;
        }
    }
    cut(line, width)
}

/// `line` cut to its first `width` cells, its links cut with it.
fn cut(mut line: MarkdownLine, width: usize) -> MarkdownLine {
    let mut cells = 0;
    let mut bytes = 0;
    let mut spans = Vec::new();
    for span in line.spans {
        let text = cut_str(&span.text, width - cells);
        cells += text.width();
        bytes += text.len();
        let whole = text.len() == span.text.len();
        if !text.is_empty() {
            spans.push(Span::new(text, span.style));
        }
        if !whole {
            break;
        }
    }
    line.spans = spans;
    line.links.retain_mut(|link| {
        link.range.end = link.range.end.min(bytes);
        link.range.start < link.range.end
    });
    line
}

/// The longest start of `text` that fits in `cells`.
fn cut_str(text: &str, cells: usize) -> String {
    let mut used = 0;
    let mut end = 0;
    for (i, c) in text.char_indices() {
        let w = c.width().unwrap_or(0);
        if used + w > cells {
            break;
        }
        used += w;
        end = i + c.len_utf8();
    }
    text[..end].to_string()
}

fn cell_width(cell: &Inline) -> usize {
    cell.spans.iter().map(|span| span.text.width()).sum()
}

fn heading(level: u8) -> SpanStyle {
    let mut style = SpanStyle::default().bold();
    if level <= 2 {
        style = style.color(Color::var("--primary"));
    }
    if level == 1 {
        style = style.underline();
    }
    style
}

fn border() -> SpanStyle {
    SpanStyle::default().color(Color::var("--border"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(source: &str, width: u16) -> Vec<String> {
        markdown_lines(source, width)
            .iter()
            .map(|line| line.text().trim_end().to_string())
            .collect()
    }

    fn style_of(line: &MarkdownLine, needle: &str) -> SpanStyle {
        line.spans
            .iter()
            .find(|span| span.text.contains(needle))
            .map(|span| span.style.clone())
            .unwrap()
    }

    #[test]
    fn blocks_are_an_empty_row_apart_and_paragraphs_wrap() {
        assert_eq!(
            texts("# Title\n\nthe quick brown fox\n\n---", 10),
            ["Title", "", "the quick", "brown fox", "", "──────────"]
        );
    }

    #[test]
    fn headings_and_inline_marks_keep_their_styles() {
        let lines = markdown_lines("# Big *it*\n\n### small\n\nsome `code` and **bold**", 40);
        let big = style_of(&lines[0], "Big");
        assert!(big.bold && big.underline);
        assert_eq!(big.color, Some(Color::var("--primary")));
        let it = style_of(&lines[0], "it");
        assert!(it.italic && it.bold);
        let small = style_of(&lines[2], "small");
        assert!(small.bold && small.color.is_none());
        assert_eq!(
            style_of(&lines[4], "code").background,
            Some(Color::var("--muted"))
        );
        assert!(style_of(&lines[4], "bold").bold);
    }

    #[test]
    fn a_code_block_fills_the_width_and_is_cut_rather_than_wrapped() {
        let lines = markdown_lines("```\nlet x = 1;\nlonger line here\n```", 12);
        let rows: Vec<String> = lines.iter().map(MarkdownLine::text).collect();
        assert_eq!(rows, [" let x = 1; ", " longer lin "]);
        assert_eq!(
            lines[0].spans[0].style.background,
            Some(Color::var("--muted"))
        );
    }

    #[test]
    fn a_quote_bars_every_row_and_wraps_inside_it() {
        assert_eq!(
            texts("> one two three\n>\n> four", 9),
            ["│ one two", "│ three", "│", "│ four"]
        );
    }

    #[test]
    fn list_items_hang_under_their_markers() {
        assert_eq!(
            texts("9. alpha beta\n10. gamma\n\n- [x] done\n- [ ] todo", 10),
            [
                " 9. alpha",
                "    beta",
                "10. gamma",
                "",
                "• [x] done",
                "• [ ] todo"
            ]
        );
    }

    #[test]
    fn nested_blocks_stack_their_prefixes() {
        assert_eq!(
            texts("- item\n  > quoted\n  - inner", 20),
            ["• item", "  │ quoted", "  • inner"]
        );
        assert_eq!(texts("> - a\n> - b", 20), ["│ • a", "│ • b"]);
    }

    #[test]
    fn a_table_aligns_its_columns_and_cuts_rows_at_the_edge() {
        let source = "| a | bb |\n|---|---|\n| ccc | d |\n| e | a long cell |";
        assert_eq!(
            texts(source, 12),
            ["a    bb", "────────────", "ccc  d", "e    a long"]
        );
        assert!(style_of(&markdown_lines(source, 12)[0], "a").bold);
    }

    #[test]
    fn a_wrapped_link_is_on_every_row_it_reaches_with_its_number() {
        let lines = markdown_lines("[first](a) then [a long link](b)", 12);
        let rows: Vec<String> = lines
            .iter()
            .map(|l| l.text().trim_end().to_string())
            .collect();
        assert_eq!(rows, ["first then a", "long link"]);
        let text = lines[0].text();
        let first: Vec<_> = lines[0]
            .links
            .iter()
            .map(|l| (&text[l.range.clone()], l.url.as_str(), l.index))
            .collect();
        assert_eq!(first, [("first", "a", 0), ("a ", "b", 1)]);
        let second = &lines[1].links;
        assert_eq!(second.len(), 1);
        assert_eq!(&lines[1].text()[second[0].range.clone()], "long link");
        assert_eq!(second[0].index, 1);
        assert_eq!(lines[1].link_at(2).map(|l| l.url.as_str()), Some("b"));
    }

    #[test]
    fn links_inside_prefixes_and_table_cells_point_at_their_text() {
        let quoted = markdown_lines("> - see [here](x)", 30);
        let line = &quoted[0];
        assert_eq!(&line.text()[line.links[0].range.clone()], "here");

        let table = markdown_lines("| a | b |\n|---|---|\n| 1 | [go](y) |", 30);
        let row = &table[2];
        assert_eq!(&row.text()[row.links[0].range.clone()], "go");
        assert_eq!(row.links[0].url, "y");
    }
}
