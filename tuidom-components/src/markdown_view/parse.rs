//! Markdown as the blocks a [`MarkdownView`](super::MarkdownView) draws, with each run of inline
//! text as spans.

use std::iter::Peekable;
use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use tuidom::spans::{Span, SpanStyle};
use tuidom::style::Color;

/// One block of a document, in the order it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Block {
    /// A heading, `level` 1 to 6.
    Heading { level: u8, text: Inline },
    /// A paragraph, wrapped to the view's width.
    Paragraph(Inline),
    /// A fenced or indented code block, its lines as written.
    Code(String),
    /// A block quote.
    Quote(Vec<Block>),
    /// A list, numbered from `start` when ordered.
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    /// A thematic break.
    Rule,
    /// A table: its header cells, then each row's.
    Table {
        header: Vec<Inline>,
        rows: Vec<Vec<Inline>>,
    },
}

/// A run of inline content: its spans, and where in their joined text each link is.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Inline {
    pub(crate) spans: Vec<Span>,
    pub(crate) links: Vec<Link>,
}

/// A link's bytes in its [`Inline`]'s text, where it goes, and its place among the document's
/// links.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Link {
    pub(crate) range: Range<usize>,
    pub(crate) url: String,
    pub(crate) index: usize,
}

/// A parsed document: its blocks, and every link's destination in the order they appear.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Parsed {
    pub(crate) blocks: Vec<Block>,
    pub(crate) links: Vec<String>,
}

impl Inline {
    /// Where the link holding byte `offset` goes, if one does.
    pub(crate) fn link_at(&self, offset: usize) -> Option<&str> {
        self.links
            .iter()
            .find(|link| link.range.contains(&offset))
            .map(|link| link.url.as_str())
    }
}

/// A list item, with its checkbox when it is a task.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub(crate) task: Option<bool>,
    pub(crate) blocks: Vec<Block>,
}

pub(crate) fn parse(source: &str) -> Parsed {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events = Parser::new_ext(source, options).peekable();
    let mut blocks = blocks(&mut events, None);
    let mut links = Vec::new();
    number(&mut blocks, &mut links);
    Parsed { blocks, links }
}

/// Number the links in `blocks` in reading order, collecting where each goes.
fn number(blocks: &mut [Block], links: &mut Vec<String>) {
    let inline = |text: &mut Inline, links: &mut Vec<String>| {
        for link in &mut text.links {
            link.index = links.len();
            links.push(link.url.clone());
        }
    };
    for block in blocks {
        match block {
            Block::Heading { text, .. } | Block::Paragraph(text) => inline(text, links),
            Block::Quote(inner) => number(inner, links),
            Block::List { items, .. } => {
                for item in items {
                    number(&mut item.blocks, links);
                }
            }
            Block::Table { header, rows } => {
                for cell in header.iter_mut().chain(rows.iter_mut().flatten()) {
                    inline(cell, links);
                }
            }
            Block::Code(_) | Block::Rule => {}
        }
    }
}

type Events<'a> = Peekable<Parser<'a>>;

/// Blocks up to `end`, or to the end of the document. Inline content outside a paragraph, as in a
/// tight list's items, becomes a paragraph of its own.
fn blocks(events: &mut Events, end: Option<TagEnd>) -> Vec<Block> {
    let mut blocks = Vec::new();
    while let Some(event) = events.peek() {
        match event {
            Event::End(tag) if Some(*tag) == end => {
                events.next();
                break;
            }
            event if is_inline(event) => {
                let inline = inlines(events, None);
                if !inline.spans.is_empty() {
                    blocks.push(Block::Paragraph(inline));
                }
            }
            _ => {
                let Some(event) = events.next() else { break };
                blocks.extend(block(events, event));
            }
        }
    }
    blocks
}

fn block(events: &mut Events, event: Event) -> Option<Block> {
    match event {
        Event::Start(Tag::Paragraph) => {
            Some(Block::Paragraph(inlines(events, Some(TagEnd::Paragraph))))
        }
        Event::Start(Tag::Heading { level, .. }) => Some(Block::Heading {
            level: heading_level(level),
            text: inlines(events, Some(TagEnd::Heading(level))),
        }),
        Event::Start(Tag::CodeBlock(_)) => {
            let mut code = String::new();
            for event in events.by_ref() {
                match event {
                    Event::Text(text) => code.push_str(&text),
                    Event::End(TagEnd::CodeBlock) => break,
                    _ => {}
                }
            }
            if code.ends_with('\n') {
                code.pop();
            }
            Some(Block::Code(code))
        }
        Event::Start(Tag::BlockQuote(kind)) => {
            Some(Block::Quote(blocks(events, Some(TagEnd::BlockQuote(kind)))))
        }
        Event::Start(Tag::List(start)) => {
            let mut items = Vec::new();
            while let Some(event) = events.next() {
                match event {
                    Event::Start(Tag::Item) => items.push(item(events)),
                    Event::End(TagEnd::List(_)) => break,
                    _ => {}
                }
            }
            Some(Block::List { start, items })
        }
        Event::Start(Tag::Table(_)) => Some(table(events)),
        Event::Start(Tag::HtmlBlock) => {
            let mut html = String::new();
            for event in events.by_ref() {
                match event {
                    Event::Html(text) | Event::Text(text) => html.push_str(&text),
                    Event::End(TagEnd::HtmlBlock) => break,
                    _ => {}
                }
            }
            Some(Block::Paragraph(Inline {
                spans: vec![Span::new(html.trim_end().to_string(), muted())],
                links: Vec::new(),
            }))
        }
        Event::Rule => Some(Block::Rule),
        // Anything else holding blocks, such as a footnote definition, shows its contents.
        Event::Start(tag) => {
            let inner = blocks(events, Some(tag.to_end()));
            Some(Block::Quote(inner))
        }
        _ => None,
    }
}

fn item(events: &mut Events) -> Item {
    let task = match events.peek() {
        Some(Event::TaskListMarker(done)) => {
            let done = *done;
            events.next();
            Some(done)
        }
        _ => None,
    };
    Item {
        task,
        blocks: blocks(events, Some(TagEnd::Item)),
    }
}

fn table(events: &mut Events) -> Block {
    let mut header = Vec::new();
    let mut rows = Vec::new();
    let mut row = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::TableCell) => row.push(inlines(events, Some(TagEnd::TableCell))),
            Event::End(TagEnd::TableHead) => header = std::mem::take(&mut row),
            Event::End(TagEnd::TableRow) => rows.push(std::mem::take(&mut row)),
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }
    Block::Table { header, rows }
}

fn is_inline(event: &Event) -> bool {
    matches!(
        event,
        Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::Start(
                Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Superscript
                    | Tag::Subscript
                    | Tag::Link { .. }
                    | Tag::Image { .. }
            )
    )
}

/// What the inline tags around a piece of text make of it.
#[derive(Default)]
struct Marks {
    strong: usize,
    emphasis: usize,
    struck: usize,
    link: usize,
    image: usize,
}

impl Marks {
    fn style(&self) -> SpanStyle {
        let mut style = SpanStyle::default();
        if self.strong > 0 {
            style = style.bold();
        }
        if self.emphasis > 0 {
            style = style.italic();
        }
        if self.struck > 0 {
            style = style.strikethrough();
        }
        if self.link > 0 {
            style = style.underline().color(Color::var("--primary"));
        } else if self.image > 0 {
            style = style.color(Color::var("--muted-foreground"));
        }
        style
    }

    fn count(&mut self, tag: TagEnd) -> Option<&mut usize> {
        match tag {
            TagEnd::Strong => Some(&mut self.strong),
            TagEnd::Emphasis => Some(&mut self.emphasis),
            TagEnd::Strikethrough => Some(&mut self.struck),
            TagEnd::Link => Some(&mut self.link),
            TagEnd::Image => Some(&mut self.image),
            _ => None,
        }
    }
}

/// Inline content up to `end`, or, with no `end`, up to the next event that is not inline.
fn inlines(events: &mut Events, end: Option<TagEnd>) -> Inline {
    let mut spans: Vec<Span> = Vec::new();
    let mut links = Vec::new();
    let mut open_links: Vec<(usize, String)> = Vec::new();
    let mut marks = Marks::default();
    let push = |spans: &mut Vec<Span>, text: &str, style: SpanStyle| match spans.last_mut() {
        Some(last) if last.style == style => last.text.push_str(text),
        _ => spans.push(Span::new(text, style)),
    };
    let joined = |spans: &[Span]| spans.iter().map(|span| span.text.len()).sum::<usize>();
    while let Some(event) = events.peek() {
        if end.is_none() {
            let open = marks.strong + marks.emphasis + marks.struck + marks.link + marks.image;
            if open == 0 && !is_inline(event) {
                break;
            }
        }
        let Some(event) = events.next() else { break };
        match event {
            Event::End(tag) if Some(tag) == end => break,
            Event::Text(text) | Event::InlineMath(text) => push(&mut spans, &text, marks.style()),
            Event::Code(code) => push(&mut spans, &code, code_style()),
            Event::InlineHtml(html) => push(&mut spans, &html, muted()),
            Event::FootnoteReference(name) => push(&mut spans, &format!("[{name}]"), muted()),
            Event::SoftBreak => push(&mut spans, " ", marks.style()),
            Event::HardBreak => push(&mut spans, "\n", marks.style()),
            Event::Start(Tag::Image { .. }) => {
                marks.image += 1;
                push(&mut spans, "[image: ", marks.style());
            }
            Event::End(TagEnd::Image) => {
                push(&mut spans, "]", marks.style());
                marks.image = marks.image.saturating_sub(1);
            }
            Event::Start(tag) => {
                if let Tag::Link { dest_url, .. } = &tag {
                    open_links.push((joined(&spans), dest_url.to_string()));
                }
                if let Some(count) = marks.count(tag.to_end()) {
                    *count += 1;
                }
            }
            Event::End(tag) => {
                if tag == TagEnd::Link
                    && let Some((start, url)) = open_links.pop()
                {
                    links.push(Link {
                        range: start..joined(&spans),
                        url,
                        index: 0,
                    });
                }
                if let Some(count) = marks.count(tag) {
                    *count = count.saturating_sub(1);
                }
            }
            _ => {}
        }
    }
    Inline { spans, links }
}

fn code_style() -> SpanStyle {
    SpanStyle::default()
        .color(Color::var("--foreground"))
        .background(Color::var("--muted"))
}

fn muted() -> SpanStyle {
    SpanStyle::default().color(Color::var("--muted-foreground"))
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}
