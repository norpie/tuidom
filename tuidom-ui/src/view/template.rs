//! How `view!` turns a `text(..)` or `frames(..)` value into content without knowing its type.
//!
//! The macro borrows the value and calls a method that two traits provide: one for anything
//! `ToString`, one for span lists. A blanket impl over `ToString` and one over span lists would
//! overlap as far as coherence knows (std may yet make `Vec<Span>` `Display`), so they are two
//! traits instead, and method probing picks the one whose bounds hold. No type is both, so at
//! most one applies at each autoderef step.

use tuidom::spans::Span;

use super::{FramesContent, TextContent};

/// A list of spans: one text node's content, or one frame.
pub trait SpanFrame {
    /// The spans, cloned out of the list.
    fn to_spans(&self) -> Vec<Span>;
}

impl SpanFrame for [Span] {
    fn to_spans(&self) -> Vec<Span> {
        self.to_vec()
    }
}

impl<const N: usize> SpanFrame for [Span; N] {
    fn to_spans(&self) -> Vec<Span> {
        self.to_vec()
    }
}

impl SpanFrame for Vec<Span> {
    fn to_spans(&self) -> Vec<Span> {
        self.clone()
    }
}

impl<F: SpanFrame + ?Sized> SpanFrame for &F {
    fn to_spans(&self) -> Vec<Span> {
        (**self).to_spans()
    }
}

/// `text(expr)` for anything `ToString`.
pub trait TextFromString {
    /// The value as plain text.
    fn __tuidom_text_content(&self) -> TextContent;
}

impl<T: ToString + ?Sized> TextFromString for T {
    fn __tuidom_text_content(&self) -> TextContent {
        TextContent::Plain(self.to_string())
    }
}

/// `text(expr)` for a list of spans.
pub trait TextFromSpans {
    /// The value as spans.
    fn __tuidom_text_content(&self) -> TextContent;
}

impl<T: SpanFrame + ?Sized> TextFromSpans for T {
    fn __tuidom_text_content(&self) -> TextContent {
        TextContent::Spans(self.to_spans())
    }
}

/// `frames(list, ..)` for a list of anything `ToString`.
pub trait FramesFromStrings {
    /// The list as plain frames.
    fn __tuidom_frames_content(&self) -> FramesContent;
}

impl<T: ?Sized> FramesFromStrings for T
where
    for<'a> &'a T: IntoIterator<Item: ToString>,
{
    fn __tuidom_frames_content(&self) -> FramesContent {
        FramesContent::Plain(self.into_iter().map(|frame| frame.to_string()).collect())
    }
}

/// `frames(list, ..)` for a list of span frames.
pub trait FramesFromSpans {
    /// The list as span frames.
    fn __tuidom_frames_content(&self) -> FramesContent;
}

impl<T: ?Sized> FramesFromSpans for T
where
    for<'a> &'a T: IntoIterator<Item: SpanFrame>,
{
    fn __tuidom_frames_content(&self) -> FramesContent {
        FramesContent::Spans(self.into_iter().map(|frame| frame.to_spans()).collect())
    }
}
