mod lines;
mod parse;
#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{
    Border, BorderCharset, Color, EdgeInsets, FlexDirection, FlexGap, Length, Overflow, Sides,
    Style, TextWrap,
};
use tuidom::{Document, NodeId};
use tuidom_ui::{
    Callback, Derived, Signal, View, boxed, component, derived, dyn_spans, spans, state, text,
    use_document, view,
};
use unicode_width::UnicodeWidthStr;

use crate::divider::{Divider, DividerProps};
use crate::scrollable::{Scrollable, ScrollableProps};
use crate::theme::{FocusMark, use_shape};
pub use lines::{LineLink, MarkdownLine, markdown_lines};
use parse::{Block, Inline, Item, Parsed, parse};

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
/// The view is a [`Scrollable`]: focus it and the arrows scroll it. While it is focused, Tab
/// moves to its next link and Shift-Tab to the previous one, scrolling it into view and drawing
/// it with the theme's focus mark, and Enter calls `on_link` for it. Shift-Tab from the first
/// link goes back to the view itself, and Tab past the last link, or Shift-Tab from the view,
/// moves focus on as usual. Leaving the view forgets the link it was on. The whole document is
/// laid out, so it suits documents of a few thousand lines rather than unbounded ones, and it is
/// laid out again when `source` changes.
///
/// `style` is merged over the view's own and should bound its height.
#[component]
pub fn MarkdownView(
    source: String,
    #[prop(default)] on_link: Callback<String>,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let links = Links {
        doc: state(use_document()),
        on_link: state(on_link),
        current: state(None),
        mark: derived(move || shape.get().focus),
    };
    let parsed = derived(move || parse(&source.get()));
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        frame.min_height(Length::Cells(0));
        frame.merge(&style.get());
        frame
    });
    view! {
        box {
            style: frame.get(),
            on_blur: move |_| links.current.set(None),
            on_key_press: move |ev| {
                let count = parsed.with(|parsed: &Parsed| parsed.links.len());
                let current = links.current.get().filter(|&i| i < count);
                let next = match ev.code {
                    KeyCode::Tab => match current {
                        None if count > 0 => Some(Some(0)),
                        Some(i) if i + 1 < count => Some(Some(i + 1)),
                        _ => None,
                    },
                    KeyCode::BackTab => current.map(|i| i.checked_sub(1)),
                    KeyCode::Enter => {
                        let url = current.and_then(|i| parsed.with(|p: &Parsed| p.links.get(i).cloned()));
                        if let Some(url) = url {
                            if let Some(on_link) = links.on_link.try_get() {
                                on_link.call(url);
                            }
                            ev.prevent_default();
                            ev.stop_propagation();
                        }
                        return;
                    }
                    _ => return,
                };
                let Some(next) = next else {
                    return;
                };
                ev.prevent_default();
                ev.stop_propagation();
                links.current.set(next);
                if let (Some(index), Some(doc)) = (next, links.doc.get())
                    && let Some(area) = doc.focused()
                {
                    reveal(&doc, area, index);
                }
            },
            Scrollable {
                style: area(),
                { column(parsed.get().blocks, 1, &links) }
            }
        }
    }
}

/// What a link needs: the document to find the offset clicked, who to tell, which link the
/// keyboard is on, and how to mark it.
#[derive(Clone, Copy)]
struct Links {
    doc: Signal<Option<Document>>,
    on_link: Signal<Callback<String>>,
    current: Signal<Option<usize>>,
    mark: Derived<FocusMark>,
}

/// The attributes a box holding links is tagged with: the numbers of its first and last link.
const FIRST: &str = "link_first";
const LAST: &str = "link_last";

/// Scroll `area` the least that shows the box holding link `index`, or its top when the box is
/// taller than the area.
fn reveal(doc: &Document, area: NodeId, index: usize) {
    let holds = |node: NodeId| {
        let Some(view) = doc.get_node(node) else {
            return false;
        };
        let bound = |key| view.attrs.get(key).and_then(|v| v.parse::<usize>().ok());
        matches!((bound(FIRST), bound(LAST)), (Some(first), Some(last)) if (first..=last).contains(&index))
    };
    let mut stack = vec![area];
    let mut found = None;
    while let Some(node) = stack.pop() {
        if holds(node) {
            found = Some(node);
            break;
        }
        if let Some(view) = doc.get_node(node) {
            stack.extend(view.children.iter().rev());
        }
    }
    let Some(target) = found
        .and_then(|node| doc.get_node(node))
        .and_then(|v| v.layout)
    else {
        return;
    };
    let Some(port) = doc
        .get_node(area)
        .and_then(|v| v.layout)
        .map(|l| l.scrollport)
    else {
        return;
    };
    let offset = doc.scroll_offset(area);
    let top = (target.rect.y - port.y).max(0) as u16;
    let bottom = top.saturating_add(target.rect.height);
    let y = if top < offset.y || target.rect.height > port.height {
        top
    } else if bottom > offset.y.saturating_add(port.height) {
        bottom - port.height
    } else {
        return;
    };
    if let Err(err) = doc.scroll_to(area, offset.x, y) {
        tracing::warn!(?area, "cannot scroll to a link: {err}");
    }
}

/// `spans`, with the bytes of the link the keyboard is on drawn in `mark`.
fn marked(text: &Inline, current: Option<usize>, mark: FocusMark) -> Vec<Span> {
    let Some(range) = current
        .and_then(|i| text.links.iter().find(|link| link.index == i))
        .map(|link| link.range.clone())
    else {
        return text.spans.clone();
    };
    let mut spans = Vec::new();
    let mut at = 0;
    for span in &text.spans {
        let end = at + span.text.len();
        let cuts = [
            at,
            range.start.clamp(at, end),
            range.end.clamp(at, end),
            end,
        ];
        for cut in cuts.windows(2) {
            let (from, to) = (cut[0], cut[1]);
            if from == to {
                continue;
            }
            let style = if range.start <= from && to <= range.end {
                focused_link(span.style.clone(), mark)
            } else {
                span.style.clone()
            };
            spans.push(Span::new(&span.text[from - at..to - at], style));
        }
        at = end;
    }
    spans
}

fn focused_link(style: SpanStyle, mark: FocusMark) -> SpanStyle {
    let (fill, text) = match mark {
        FocusMark::Ring => ("--ring", "--background"),
        FocusMark::Reverse => ("--foreground", "--background"),
        _ => ("--primary", "--primary-foreground"),
    };
    style.background(Color::var(fill)).color(Color::var(text))
}

fn area() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.flex_shrink(1.0);
    style.min_height(Length::Cells(0));
    style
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
    if text.links.is_empty() {
        let mut style = style;
        style.merge(&layout);
        return spans(text.spans).style(style).into();
    }
    let links = *links;
    let first = text.links.iter().map(|link| link.index).min().unwrap_or(0);
    let last = text.links.iter().map(|link| link.index).max().unwrap_or(0);
    let shown = text.clone();
    let node = dyn_spans(move || marked(&shown, links.current.get(), links.mark.get()));
    boxed()
        .style(layout)
        .attr(FIRST, first.to_string())
        .attr(LAST, last.to_string())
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
