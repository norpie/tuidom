mod parse;
#[cfg(test)]
mod tests;

use tuidom::Document;
use tuidom::style::{
    Border, BorderCharset, Color, EdgeInsets, FlexDirection, FlexGap, Length, Overflow, Sides,
    Style, TextWrap,
};
use tuidom_ui::{
    Callback, Signal, View, boxed, component, derived, spans, state, text, use_document, view,
};
use unicode_width::UnicodeWidthStr;

use crate::divider::{Divider, DividerProps};
use crate::scrollable::{Scrollable, ScrollableProps};
use parse::{Block, Inline, Item, parse};

/// `source` as Markdown, laid out for the terminal and scrolled when it is taller than the view.
///
/// Headings are bold, the first two levels in `--primary`, and paragraphs wrap to the view's
/// width with emphasis in italic, strong text in bold, links underlined in `--primary` and inline
/// code on `--muted`. Code blocks are drawn on `--muted` as written, cut at the edge rather than
/// wrapped. Block quotes have a bar in `--border` down their left side, lists a `•` or a number
/// per item and a `[x]` or `[ ]` for a task, and a table its columns as wide as their widest
/// cell. `~~Struck~~` text is struck through. Images, shown as their alt text, and raw HTML,
/// shown as written, are drawn in `--muted-foreground`.
///
/// A click on a link calls `on_link` with where it goes, as written in the source; following it,
/// or not, is up to the app.
///
/// The view is a [`Scrollable`]: focus it and the arrows scroll it. The whole document is laid
/// out, so it suits documents of a few thousand lines rather than unbounded ones, and it is laid
/// out again when `source` changes.
///
/// `style` is merged over the scrolling area's own and should bound its height.
#[component]
pub fn MarkdownView(
    source: String,
    #[prop(default)] on_link: Callback<String>,
    #[prop(default)] style: Style,
) -> View {
    let links = Links {
        doc: state(use_document()),
        on_link: state(on_link),
    };
    let blocks = derived(move || parse(&source.get()));
    let area = derived(move || {
        let mut area = Style::new();
        area.min_height(Length::Cells(0));
        area.merge(&style.get());
        area
    });
    view! {
        Scrollable {
            style: area.get(),
            { column(blocks.get(), 1, &links) }
        }
    }
}

/// What a click on a link needs: the document to find the offset clicked, and who to tell.
#[derive(Clone, Copy)]
struct Links {
    doc: Signal<Option<Document>>,
    on_link: Signal<Callback<String>>,
}

/// `blocks` one under the other, `gap` rows apart.
fn column(blocks: Vec<Block>, gap: u16, links: &Links) -> View {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    style.gap(FlexGap::new(gap, 0));
    boxed()
        .style(style)
        .children(blocks.into_iter().map(|b| block(b, links)))
        .into()
}

fn block(block: Block, links: &Links) -> View {
    match block {
        Block::Heading { level, text } => inline(text, heading(level), stretched(), links),
        Block::Paragraph(text) => inline(text, wrapped(), stretched(), links),
        Block::Code(code) => boxed()
            .style(code_block())
            .child(text(code).style(code_text()))
            .into(),
        Block::Quote(blocks) => boxed()
            .style(quote())
            .child(column(blocks, 1, links))
            .into(),
        Block::List { start, items } => list(start, items, links),
        Block::Rule => view! { Divider {} },
        Block::Table { header, rows } => table(header, rows, links),
    }
}

/// `text` drawn in `style`, laid out with `layout`. With links in it, it sits in a box that
/// finds the link under a click, since a text node takes no listeners.
fn inline(text: Inline, style: Style, layout: Style, links: &Links) -> View {
    let node = spans(text.spans.clone());
    if text.links.is_empty() {
        let mut style = style;
        style.merge(&layout);
        return node.style(style).into();
    }
    let links = *links;
    boxed()
        .style(layout)
        .child(node.style(style))
        .on_click(move |ev| {
            let Some(point) = links
                .doc
                .get()
                .and_then(|doc| doc.text_offset_at(ev.x, ev.y))
            else {
                return;
            };
            let Some(url) = text.link_at(point.offset) else {
                return;
            };
            if let Some(on_link) = links.on_link.try_get() {
                on_link.call(url.to_string());
            }
        })
        .into()
}

fn list(start: Option<u64>, items: Vec<Item>, links: &Links) -> View {
    let markers: Vec<String> = (0..items.len())
        .map(|i| match start {
            Some(first) => format!("{}.", first + i as u64),
            None => "•".to_string(),
        })
        .collect();
    let width = markers.iter().map(|m| m.width()).max().unwrap_or(1);
    let rows: Vec<View> = items
        .into_iter()
        .zip(markers)
        .map(|(item, marker)| {
            let task = match item.task {
                Some(true) => "[x] ",
                Some(false) => "[ ] ",
                None => "",
            };
            let marker = format!("{marker:>width$} {task}");
            boxed()
                .child(text(marker).style(marker_style()))
                .child(boxed().style(grow()).child(column(item.blocks, 0, links)))
                .into()
        })
        .collect();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    boxed().style(style).children(rows).into()
}

fn table(header: Vec<Inline>, rows: Vec<Vec<Inline>>, links: &Links) -> View {
    let columns = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut widths = vec![0_usize; columns];
    for row in std::iter::once(&header).chain(&rows) {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell_width(cell));
        }
    }
    let total = widths.iter().sum::<usize>() + 2 * columns.saturating_sub(1);
    let head = table_row(header, &widths, true, links);
    let rule = "─".repeat(total);
    let body: Vec<View> = rows
        .into_iter()
        .map(|row| table_row(row, &widths, false, links))
        .collect();
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    boxed()
        .style(style)
        .child(head)
        .child(text(rule).style(rule_style()))
        .children(body)
        .into()
}

fn table_row(cells: Vec<Inline>, widths: &[usize], header: bool, links: &Links) -> View {
    let cells: Vec<View> = widths
        .iter()
        .enumerate()
        .map(|(i, &width)| {
            let content = cells.get(i).cloned().unwrap_or_default();
            let mut cell = Style::new();
            cell.width(Length::Cells(u16::try_from(width).unwrap_or(u16::MAX)));
            cell.flex_shrink(0.0);
            let mut text = Style::new();
            text.bold(header);
            inline(content, text, cell, links)
        })
        .collect();
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 2));
    style.flex_shrink(0.0);
    boxed().style(style).children(cells).into()
}

fn cell_width(cell: &Inline) -> usize {
    cell.spans.iter().map(|span| span.text.width()).sum()
}

fn heading(level: u8) -> Style {
    let mut style = wrapped();
    style.bold(true);
    if level <= 2 {
        style.color(Color::var("--primary"));
    }
    if level == 1 {
        style.underline(true);
    }
    style
}

fn wrapped() -> Style {
    let mut style = Style::new();
    style.text_wrap(TextWrap::Wrap);
    style
}

fn stretched() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_shrink(0.0);
    style
}

fn code_block() -> Style {
    let mut style = Style::new();
    style.background(Color::var("--muted"));
    style.padding(EdgeInsets::symmetric(1, 0));
    style.overflow_x(Overflow::Clip);
    style.flex_shrink(0.0);
    style
}

fn code_text() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--foreground"));
    style.flex_shrink(0.0);
    style
}

fn quote() -> Style {
    let mut style = Style::new();
    // A column, so the blocks inside are stretched to the quote's width and wrap within it.
    style.flex_direction(FlexDirection::Column);
    style.border(
        Border::new(BorderCharset::single()).with_sides(Sides::new(false, false, false, true)),
    );
    style.border_color(Color::var("--border"));
    style.padding(EdgeInsets::new(0, 0, 0, 1));
    style.flex_shrink(0.0);
    style
}

fn marker_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style.flex_shrink(0.0);
    style
}

fn rule_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--border"));
    style
}

fn grow() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.flex_grow(1.0);
    style.flex_shrink(1.0);
    style.min_width(Length::Cells(0));
    style
}
