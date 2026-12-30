use std::ops::Range;

use tuidom::spans::{Span, SpanStyle, wrap};
use tuidom::style::Color;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::parse::{Block, Inline, Item, parse};

/// One row of Markdown laid out by [`markdown_lines`]: its text as spans, and the links in it.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct MarkdownLine {
    /// The row's text, each piece in its style, colored with palette variables.
    pub spans: Vec<Span>,
    /// The links on the row, in the order they appear.
    pub links: Vec<LineLink>,
}

/// A link on a [`MarkdownLine`], or the part of one on that line when it wraps.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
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
/// their columns shrunk and their cells wrapped to fit, an empty row between body rows when one
/// wrapped, or each row stacked as `Header: value` lines when the columns cannot shrink enough; no
/// table text is cut. Blocks are an empty row apart. Colors are palette variables, so the rows
/// follow the theme of the node they are drawn in.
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
    let mut over = style.clone();
    over.color = over.color.or_else(|| base.color.clone());
    over.background = over.background.or_else(|| base.background.clone());
    over.bold |= base.bold;
    over.italic |= base.italic;
    over.underline |= base.underline;
    over.strikethrough |= base.strikethrough;
    over.dim |= base.dim;
    over
}

/// `line` after `prefix`, its links moved past it.
fn prefixed(prefix: Span, line: MarkdownLine) -> MarkdownLine {
    hung(
        MarkdownLine {
            spans: vec![prefix],
            links: Vec::new(),
        },
        line,
    )
}

/// `line` after `prefix`, with the links of both.
fn hung(mut prefix: MarkdownLine, line: MarkdownLine) -> MarkdownLine {
    let shift: usize = prefix.spans.iter().map(|span| span.text.len()).sum();
    prefix.links.extend(line.links.into_iter().map(|mut link| {
        link.range = link.range.start + shift..link.range.end + shift;
        link
    }));
    prefix.spans.extend(line.spans);
    prefix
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

/// The widest a column is cut down to when a table has to shrink, unless a word is narrower.
const WORD_FLOOR: usize = 12;

fn table(header: &[Inline], rows: &[Vec<Inline>], width: u16) -> Vec<MarkdownLine> {
    let columns = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut natural = vec![0_usize; columns];
    let mut floors = vec![0_usize; columns];
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        for (i, cell) in row.iter().enumerate() {
            natural[i] = natural[i].max(cell_width(cell));
            floors[i] = floors[i].max(widest_word(cell));
        }
    }
    for (floor, &natural) in floors.iter_mut().zip(&natural) {
        *floor = (*floor).min(WORD_FLOOR).min(natural);
    }
    let width = usize::from(width);
    match column_widths(&natural, &floors, width) {
        Some(widths) => grid(header, rows, &widths, width),
        None => records(header, rows, width),
    }
}

/// Column widths for a table of `natural` widths in `room` cells, `None` when even the `floors`
/// do not fit. A table that fits keeps its natural widths; otherwise the cells left over after the
/// floors are shared out in proportion to how far each column is above its floor, so the widths
/// fill `room` exactly.
fn column_widths(natural: &[usize], floors: &[usize], room: usize) -> Option<Vec<usize>> {
    let gaps = 2 * natural.len().saturating_sub(1);
    let avail = room.checked_sub(gaps)?;
    if natural.iter().sum::<usize>() <= avail {
        return Some(natural.to_vec());
    }
    let spare = avail.checked_sub(floors.iter().sum())?;
    let want: Vec<usize> = natural.iter().zip(floors).map(|(n, f)| n - f).collect();
    let total: usize = want.iter().sum();
    let mut widths: Vec<usize> = floors
        .iter()
        .zip(&want)
        .map(|(f, w)| f + spare * w / total)
        .collect();
    let mut left = avail - widths.iter().sum::<usize>();
    while left > 0 {
        for (width, &natural) in widths.iter_mut().zip(natural) {
            if left > 0 && *width < natural {
                *width += 1;
                left -= 1;
            }
        }
    }
    Some(widths)
}

fn widest_word(cell: &Inline) -> usize {
    cell_text(cell)
        .split(is_break_space)
        .map(|word| word.width())
        .max()
        .unwrap_or(0)
}

/// Whether text wraps after `c`. Repeats the rule the engine wraps by, which is private there:
/// the no-break spaces are whitespace that stays joined to the words around it.
fn is_break_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

fn cell_text(cell: &Inline) -> String {
    cell.spans.iter().map(|span| span.text.as_str()).collect()
}

/// A width in cells as the `u16` the wrapper takes, at least 1.
fn cells(width: usize) -> u16 {
    u16::try_from(width).unwrap_or(u16::MAX).max(1)
}

/// `cell` wrapped to `width`, each row without its trailing whitespace.
fn cell_rows(cell: &Inline, base: &SpanStyle, width: usize) -> Vec<MarkdownLine> {
    wrapped(cell, base, cells(width))
        .into_iter()
        .map(trim_end)
        .collect()
}

/// The table as columns of `widths`, its cells wrapped, a row as tall as its tallest cell.
fn grid(
    header: &[Inline],
    rows: &[Vec<Inline>],
    widths: &[usize],
    width: usize,
) -> Vec<MarkdownLine> {
    let total = widths.iter().sum::<usize>() + 2 * widths.len().saturating_sub(1);
    let mut lines = table_row(header, widths, true);
    lines.push(MarkdownLine {
        spans: vec![Span::new("─".repeat(total.min(width)), border())],
        links: Vec::new(),
    });
    let body: Vec<Vec<MarkdownLine>> = rows
        .iter()
        .map(|row| table_row(row, widths, false))
        .collect();
    let spaced = body.iter().any(|row| row.len() > 1);
    for (i, row) in body.into_iter().enumerate() {
        if spaced && i > 0 {
            lines.push(MarkdownLine::default());
        }
        lines.extend(row);
    }
    lines
}

/// One row of a table as the lines it takes, each cell padded to its column.
fn table_row(cells: &[Inline], widths: &[usize], header: bool) -> Vec<MarkdownLine> {
    let base = if header {
        SpanStyle::default().bold()
    } else {
        SpanStyle::default()
    };
    let empty = Inline::default();
    let columns: Vec<Vec<MarkdownLine>> = widths
        .iter()
        .enumerate()
        .map(|(i, &column)| cell_rows(cells.get(i).unwrap_or(&empty), &base, column))
        .collect();
    let height = columns.iter().map(Vec::len).max().unwrap_or(0).max(1);
    (0..height)
        .map(|r| {
            let mut line = MarkdownLine::default();
            for (i, &column) in widths.iter().enumerate() {
                if i > 0 {
                    line.spans.push(Span::plain("  "));
                }
                let used = match columns[i].get(r) {
                    Some(cell) => {
                        let used = cell.text().width();
                        line = hung(line, cell.clone());
                        used
                    }
                    None => 0,
                };
                let pad = column.saturating_sub(used);
                if pad > 0 && i + 1 < widths.len() {
                    line.spans.push(Span::plain(" ".repeat(pad)));
                }
            }
            line
        })
        .collect()
}

/// A table whose columns cannot shrink to the width, each body row as a record of
/// `Header: value` lines, the records an empty line apart.
fn records(header: &[Inline], rows: &[Vec<Inline>], width: usize) -> Vec<MarkdownLine> {
    let columns = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let empty = Inline::default();
    let bold = SpanStyle::default().bold();
    let mut lines = Vec::new();
    if rows.is_empty() {
        for name in header
            .iter()
            .filter(|name| !cell_text(name).trim().is_empty())
        {
            lines.extend(cell_rows(name, &bold, width));
        }
    }
    for (n, row) in rows.iter().enumerate() {
        if n > 0 {
            lines.push(MarkdownLine::default());
        }
        for i in 0..columns {
            let name = header.get(i).unwrap_or(&empty);
            let value = row.get(i).unwrap_or(&empty);
            let blank = cell_text(value).trim().is_empty();
            if cell_text(name).trim().is_empty() {
                if !blank {
                    lines.extend(cell_rows(value, &SpanStyle::default(), width));
                }
                continue;
            }
            let mut label = name.clone();
            for span in &mut label.spans {
                span.text = span.text.replace('\n', " ");
            }
            label.spans.push(Span::plain(":"));
            let mut label_rows = cell_rows(&label, &bold, width);
            let first = label_rows.first().map_or(0, |line| line.text().width());
            if blank {
                lines.extend(label_rows);
            } else if label_rows.len() == 1 && first < width / 2 {
                let indent = first + 1;
                let mut head = label_rows.remove(0);
                head.spans.push(Span::plain(" "));
                let value_rows = cell_rows(value, &SpanStyle::default(), width - indent);
                for (r, line) in value_rows.into_iter().enumerate() {
                    let prefix = if r == 0 {
                        head.clone()
                    } else {
                        MarkdownLine {
                            spans: vec![Span::plain(" ".repeat(indent))],
                            links: Vec::new(),
                        }
                    };
                    lines.push(hung(prefix, line));
                }
            } else {
                lines.extend(label_rows);
                lines.extend(cell_rows(value, &SpanStyle::default(), width));
            }
        }
    }
    lines
}

/// `line` without trailing whitespace, its links cut to the text left.
fn trim_end(mut line: MarkdownLine) -> MarkdownLine {
    while let Some(last) = line.spans.last_mut() {
        let kept = last.text.trim_end().len();
        if kept == 0 {
            line.spans.pop();
        } else {
            last.text.truncate(kept);
            break;
        }
    }
    let len: usize = line.spans.iter().map(|span| span.text.len()).sum();
    line.links.retain_mut(|link| {
        link.range.end = link.range.end.min(len);
        link.range.start < link.range.end
    });
    line
}

/// The longest start of `text` that fits in `cells`.
fn cut_str(text: &str, cells: usize) -> String {
    let mut used = 0;
    let mut end = 0;
    for (i, c) in text.char_indices() {
        // A control character has no width of its own and is drawn as one blank.
        let w = c.width().unwrap_or(1);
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
    fn a_cut_code_line_counts_a_tab_as_the_one_column_it_takes() {
        let lines = markdown_lines("```\n\t\tlonger line here\n```", 12);
        assert_eq!(lines[0].text(), " \t\tlonger l ");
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
    fn a_table_that_fits_keeps_its_columns() {
        let source = "| a | bb |\n|---|---|\n| ccc | d |\n| e | a long cell |";
        assert_eq!(
            texts(source, 20),
            ["a    bb", &"─".repeat(16), "ccc  d", "e    a long cell"]
        );
        assert!(style_of(&markdown_lines(source, 20)[0], "a").bold);
    }

    #[test]
    fn a_table_wider_than_the_width_shrinks_its_columns_and_wraps_its_cells() {
        let source = "| name | notes |\n|---|---|\n| alpha | some long words here to push |\n| beta | short |";
        let rows = texts(source, 20);
        assert_eq!(
            rows,
            [
                "name   notes",
                &"─".repeat(20),
                "alpha  some long",
                "       words here to",
                "       push",
                "",
                "beta   short",
            ]
        );
        for line in markdown_lines(source, 20) {
            assert!(line.text().width() <= 20);
        }
    }

    #[test]
    fn a_table_whose_columns_cannot_fit_is_stacked_as_records() {
        let source = "| id | name | kind | size | note |\n|---|---|---|---|---|\n\
            | 1 | abcdefghijkl | mnopqrstuvwx | yz | 0123456789ab |\n\
            | 2 | x | y | z | one two three four five |";
        assert_eq!(
            texts(source, 20),
            [
                "id: 1",
                "name: abcdefghijkl",
                "kind: mnopqrstuvwx",
                "size: yz",
                "note: 0123456789ab",
                "",
                "id: 2",
                "name: x",
                "kind: y",
                "size: z",
                "note: one two three",
                "      four five",
            ]
        );
    }

    #[test]
    fn a_header_only_table_that_cannot_fit_still_shows_its_headers() {
        let source = "| aaaaaaaaaaaaaaa | bbbbbbbbbbbbbbb | ccccccccccccccc |\n|---|---|---|";
        assert_eq!(
            texts(source, 20),
            ["aaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbb", "ccccccccccccccc"]
        );
    }

    #[test]
    fn a_long_label_sits_above_its_value_and_an_empty_value_leaves_the_label_alone() {
        let source = "| a very long heading | b |\n|---|---|\n| some value here | |";
        assert_eq!(
            texts(source, 9),
            ["a very", "long", "heading:", "some", "value", "here", "b:"]
        );
    }

    #[test]
    fn a_link_in_a_wrapped_cell_keeps_its_number_on_every_row() {
        let lines = markdown_lines("| a | b |\n|---|---|\n| [one two three](u) | x |", 8);
        let linked: Vec<_> = lines.iter().filter(|l| !l.links.is_empty()).collect();
        assert_eq!(linked.len(), 3);
        let seen: Vec<_> = linked
            .iter()
            .map(|l| {
                let link = &l.links[0];
                (
                    l.text()[link.range.clone()].to_string(),
                    link.url.as_str(),
                    link.index,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("one".to_string(), "u", 0),
                ("two".to_string(), "u", 0),
                ("three".to_string(), "u", 0)
            ]
        );

        let stacked = markdown_lines("| head | other |\n|---|---|\n| [a link here](z) | x |", 6);
        let mut seen = Vec::new();
        for line in &stacked {
            let text = line.text();
            for link in &line.links {
                seen.push((text[link.range.clone()].to_string(), link.index));
            }
        }
        assert_eq!(seen, [("a link".to_string(), 0), ("here".to_string(), 0)]);
    }

    #[test]
    fn a_table_at_width_one_lays_out_without_losing_text() {
        let stacked = texts("| ab | c |\n|---|---|\n| de | f |", 1);
        let chars: Vec<char> = stacked.concat().chars().filter(|&c| c != ':').collect();
        assert_eq!(chars.iter().collect::<String>(), "abdecf");

        let grid = texts("| a |\n|---|\n| b |", 1);
        assert_eq!(grid, ["a", "─", "b"]);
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
