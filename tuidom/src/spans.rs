//! Text drawn in more than one style within a single Text node, for highlighted code or rich
//! text.
//!
//! A node's text is set as [`Span`]s with
//! [`Document::set_text_spans`](crate::Document::set_text_spans): the spans' text joined is the
//! node's content, so layout, wrapping and selection treat it as any other text, and each span's
//! [`SpanStyle`] is drawn over the node's own style for the cells it covers.

use std::ops::Range;

use crate::style::Color;
use crate::text::{lines, rows};

/// A piece of a Text node's content and the style it is drawn in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    /// The text, appended after the spans before it.
    pub text: String,
    /// How the text is drawn, over the node's own style.
    pub style: SpanStyle,
}

impl Span {
    /// `text` drawn in `style`.
    pub fn new(text: impl Into<String>, style: SpanStyle) -> Self {
        Span {
            text: text.into(),
            style,
        }
    }

    /// `text` drawn in the node's own style.
    pub fn plain(text: impl Into<String>) -> Self {
        Span::new(text, SpanStyle::default())
    }
}

/// How a [`Span`] is drawn, each part falling back to the node's own resolved style.
///
/// Colors are expressions, evaluated when the node is painted against the color variables in
/// scope at the node, with [`Color::CurrentBg`] and [`Color::CurrentFg`] meaning the node's own
/// background and color. So a span in `Color::var("--primary")` follows a theme change with no
/// new spans set. The attributes add to the node's: a span cannot unset a bold the node has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpanStyle {
    /// Glyph color. Unset takes the node's `color`.
    pub color: Option<Color>,
    /// Background behind the glyphs. Unset shows what is behind the node's text, as for plain
    /// text.
    pub background: Option<Color>,
    /// Bold glyphs.
    pub bold: bool,
    /// Italic glyphs.
    pub italic: bool,
    /// Underlined glyphs.
    pub underline: bool,
    /// Struck-through glyphs.
    pub strikethrough: bool,
    /// Dim glyphs, at reduced intensity.
    pub dim: bool,
}

impl SpanStyle {
    /// Draw the glyphs in `color`.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Draw `color` behind the glyphs.
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// Draw the glyphs bold.
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Draw the glyphs italic.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Underline the glyphs.
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    /// Strike through the glyphs.
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    /// Draw the glyphs dim, at reduced intensity.
    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    fn is_plain(&self) -> bool {
        *self == SpanStyle::default()
    }
}

/// A styled byte range of a Text node's content, as
/// [`NodeKindView::Text`](crate::NodeKindView::Text) reports it. Ranges are in order and do not
/// overlap; text in none of them is drawn in the node's own style.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// The bytes of the content the style covers.
    pub range: Range<usize>,
    /// The style they are drawn in.
    pub style: SpanStyle,
}

/// The content `spans` join into, and the runs of those not drawn in the node's own style.
pub(crate) fn join(spans: impl IntoIterator<Item = Span>) -> (String, Vec<TextRun>) {
    let mut content = String::new();
    let mut runs = Vec::new();
    for span in spans {
        let start = content.len();
        content.push_str(&span.text);
        if !span.text.is_empty() && !span.style.is_plain() {
            runs.push(TextRun {
                range: start..content.len(),
                style: span.style,
            });
        }
    }
    (content, runs)
}

/// The rows a Text node holding `spans` shows at `width` cells with `text_wrap: Wrap`, each as the
/// spans it holds, cut where the rows break. A `width` of 0 breaks only at line ends.
///
/// Rows break as the node's do, by the same rules: a line ends at a `\n`, which no row holds, and
/// breaks after a run of whitespace, which stays at the end of the upper row even where it runs
/// past `width`. For drawing text through a viewport the app keeps itself, one row per line, where
/// a single wrapping node cannot be used. Empty spans are dropped; an empty line is a row with
/// none.
pub fn wrap(spans: &[Span], width: u16) -> Vec<Vec<Span>> {
    let content: String = spans.iter().map(|span| span.text.as_str()).collect();
    let mut bounds = Vec::with_capacity(spans.len());
    let mut at = 0;
    for span in spans {
        bounds.push((at, at + span.text.len(), &span.style));
        at += span.text.len();
    }
    rows(lines(&content), Some(width))
        .map(|row| {
            let (from, to) = (row.start, row.start + row.text.len());
            bounds
                .iter()
                .filter(|&&(start, end, _)| start < end && start < to && end > from)
                .map(|&(start, end, style)| {
                    Span::new(&content[start.max(from)..end.min(to)], style.clone())
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headless::{HeadlessRuntime, ScreenColor};
    use crate::style::{Length, Style, TextWrap};
    use crate::{Document, NodeId, NodeKindView};

    /// A text node `width` cells wide holding `spans`, laid out and painted on a 12×3 screen.
    fn painted(spans: Vec<Span>, width: u16, wrap: bool) -> (HeadlessRuntime, NodeId) {
        let doc = Document::new().unwrap();
        let text = doc.create_text("").unwrap();
        let mut style = Style::new();
        style.width(Length::Cells(width));
        if wrap {
            style.text_wrap(TextWrap::Wrap);
        }
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();
        doc.set_text_spans(text, spans).unwrap();
        let mut runtime = HeadlessRuntime::new(doc, 12, 3);
        runtime.render().unwrap();
        (runtime, text)
    }

    fn fg(runtime: &HeadlessRuntime, x: i32, y: i32) -> ScreenColor {
        runtime.get_cell(x, y).unwrap().fg.unwrap()
    }

    fn reddish(color: ScreenColor) -> bool {
        color.r > 200 && color.g < 80 && color.b < 80
    }

    fn red() -> SpanStyle {
        SpanStyle::default().color(Color::red())
    }

    #[test]
    fn a_run_draws_its_own_color_and_attributes_over_the_nodes() {
        let (runtime, _) = painted(
            vec![
                Span::plain("ab"),
                Span::new("cd", red().bold().background(Color::blue())),
                Span::plain("ef"),
            ],
            12,
            false,
        );
        assert!(!reddish(fg(&runtime, 1, 0)));
        assert!(reddish(fg(&runtime, 2, 0)));
        assert!(reddish(fg(&runtime, 3, 0)));
        assert!(!reddish(fg(&runtime, 4, 0)));

        let styled = runtime.get_cell(2, 0).unwrap();
        assert!(styled.bold);
        assert!(styled.bg.unwrap().b > 200);
        let plain = runtime.get_cell(4, 0).unwrap();
        assert!(!plain.bold);
        assert_ne!(plain.bg, styled.bg);
    }

    #[test]
    fn strikethrough_and_dim_reach_the_cells_from_a_run_and_from_the_node() {
        let (runtime, text) = painted(
            vec![
                Span::new("a", SpanStyle::default().strikethrough()),
                Span::new("b", SpanStyle::default().dim()),
                Span::plain("c"),
            ],
            12,
            false,
        );
        let cell = |x| runtime.get_cell(x, 0).unwrap();
        assert!(cell(0).strikethrough && !cell(0).dim);
        assert!(cell(1).dim && !cell(1).strikethrough);
        assert!(!cell(2).strikethrough && !cell(2).dim);

        let mut runtime = runtime;
        let doc = runtime.document().clone();
        let mut style = Style::new();
        style.strikethrough(true);
        style.dim(true);
        doc.set_style(text, &style).unwrap();
        runtime.render().unwrap();
        let cell = runtime.get_cell(2, 0).unwrap();
        assert!(cell.strikethrough && cell.dim);
    }

    #[test]
    fn a_run_keeps_its_style_on_the_row_a_wrap_moves_it_to() {
        let (runtime, _) = painted(vec![Span::plain("one "), Span::new("two", red())], 4, true);
        assert_eq!(runtime.get_cell(0, 1).unwrap().text, "t");
        assert!(reddish(fg(&runtime, 0, 1)));
        assert!(!reddish(fg(&runtime, 0, 0)));
    }

    #[test]
    fn a_runs_variable_color_follows_the_variable() {
        let (mut runtime, _) = painted(
            vec![Span::new(
                "x",
                SpanStyle::default().color(Color::var("--accent")),
            )],
            12,
            false,
        );
        let doc = runtime.document().clone();
        doc.set_color_var("--accent", Color::red());
        runtime.render().unwrap();
        assert!(reddish(fg(&runtime, 0, 0)));

        doc.set_color_var("--accent", Color::blue());
        runtime.render().unwrap();
        assert!(fg(&runtime, 0, 0).b > 200);
    }

    #[test]
    fn the_view_reports_the_runs_and_plain_content_clears_them() {
        let (runtime, text) = painted(vec![Span::plain("a"), Span::new("b", red())], 12, false);
        let doc = runtime.document();
        let NodeKindView::Text { content, runs } = doc.get_node(text).unwrap().kind else {
            panic!("not text");
        };
        assert_eq!(&*content, "ab");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].range, 1..2);

        doc.set_text_content(text, "ab").unwrap();
        let NodeKindView::Text { runs, .. } = doc.get_node(text).unwrap().kind else {
            panic!("not text");
        };
        assert!(runs.is_empty());
    }

    #[test]
    fn restyling_the_same_text_repaints_without_a_relayout() {
        let (mut runtime, text) = painted(vec![Span::plain("ab")], 12, false);
        let doc = runtime.document().clone();
        doc.set_text_spans(text, [Span::new("ab", red())]).unwrap();
        assert!(!crate::lock::mutex(&doc.inner.layout).needs_compute(12, 3));
        runtime.render().unwrap();
        assert!(reddish(fg(&runtime, 0, 0)));
    }

    #[test]
    fn spans_join_into_content_with_runs_for_the_styled_ones() {
        let (content, runs) = join([
            Span::plain("let "),
            Span::new("x", SpanStyle::default().bold()),
            Span::new("", SpanStyle::default().italic()),
            Span::plain(" = 1"),
        ]);
        assert_eq!(content, "let x = 1");
        assert_eq!(
            runs,
            [TextRun {
                range: 4..5,
                style: SpanStyle::default().bold()
            }]
        );
    }

    /// The rows a wrapping Text node `width` cells wide paints `spans` in, trimmed, beside the
    /// rows `wrap` gives, joined and trimmed.
    fn painted_and_wrapped(spans: Vec<Span>, width: u16) -> (Vec<String>, Vec<String>) {
        let doc = Document::new().unwrap();
        let text = doc.create_text("").unwrap();
        let mut style = Style::new();
        style.width(Length::Cells(width));
        style.text_wrap(TextWrap::Wrap);
        doc.set_style(text, &style).unwrap();
        doc.append_child(doc.root(), text).unwrap();
        doc.set_text_spans(text, spans.clone()).unwrap();
        let mut runtime = HeadlessRuntime::new(doc, width, 10);
        runtime.render().unwrap();
        let wrapped: Vec<String> = wrap(&spans, width)
            .iter()
            .map(|row| {
                let joined: String = row.iter().map(|span| span.text.as_str()).collect();
                joined.trim_end().to_string()
            })
            .collect();
        let painted = (0..wrapped.len() as i32 + 1)
            .map(|y| {
                let region = runtime.get_screen_region(0, y, width, 1);
                let row: String = region
                    .cells
                    .iter()
                    .filter(|cell| !cell.is_wide_continuation)
                    .map(|cell| cell.text.as_str())
                    .collect();
                row.trim_end().to_string()
            })
            .collect::<Vec<_>>();
        (painted, wrapped)
    }

    #[test]
    fn wrapped_rows_are_the_rows_a_wrapping_text_node_paints() {
        let cases: Vec<Vec<Span>> = vec![
            vec![Span::plain("the quick brown fox jumps over")],
            vec![Span::plain("abcdefghijklmnop qr")],
            vec![Span::plain("日本語のテキスト")],
            vec![Span::plain("one\n\ntwo three four")],
            vec![
                Span::plain("a styled "),
                Span::new("word that runs", red()),
                Span::plain(" on"),
            ],
        ];
        for spans in cases {
            let (mut painted, wrapped) = painted_and_wrapped(spans.clone(), 8);
            assert_eq!(painted.pop().as_deref(), Some(""), "{spans:?}");
            assert_eq!(painted, wrapped, "{spans:?}");
        }
    }

    #[test]
    fn a_span_broken_across_rows_keeps_its_style_on_both() {
        let rows = wrap(
            &[
                Span::plain("ab "),
                Span::new("cd ef", red()),
                Span::plain(""),
            ],
            5,
        );
        assert_eq!(
            rows,
            [
                vec![Span::plain("ab "), Span::new("cd ", red())],
                vec![Span::new("ef", red())],
            ]
        );
    }

    #[test]
    fn a_newline_ends_a_row_and_an_empty_line_has_no_spans() {
        let rows = wrap(&[Span::plain("a\n"), Span::new("\nb", red())], 0);
        assert_eq!(
            rows,
            [vec![Span::plain("a")], vec![], vec![Span::new("b", red())]]
        );
    }
}
