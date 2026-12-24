mod lines;
mod parse;
#[cfg(test)]
mod tests;

use std::ops::Range;

use tuidom::event::KeyCode;
use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{Color, FlexDirection, Length, Overflow, Style};
use tuidom_ui::{
    Callback, Children, NodeRef, View, boxed, component, derived, dyn_spans, state, view,
    virtual_list, virtual_list_ref,
};

use crate::autofocus::focus_on_mount;
use crate::log_view::scroll_by_key;
use crate::theme::{FocusMark, use_shape};
pub use lines::{LineLink, MarkdownLine, markdown_lines};

/// `source` as Markdown, laid out for the terminal and scrolled when it is taller than the view.
///
/// Headings are bold, the first two levels in `--primary`, and paragraphs wrap to the view's
/// width with emphasis in italic, strong text in bold, links underlined in `--primary` and inline
/// code on `--muted`. Code blocks are drawn on `--muted` as written, cut at the edge rather than
/// wrapped. Block quotes have a bar in `--border` down their left side, lists a `•` or a number
/// per item and a `[x]` or `[ ]` for a task, and a table its columns shrunk and its cells
/// wrapped to fit, or stacked as `Header: value` records when its columns cannot shrink enough.
/// `~~Struck~~` text is struck through. Images, shown as their alt text, and raw HTML, shown as
/// written, are drawn in `--muted-foreground`. The rows are those of [`markdown_lines`] at the
/// view's width less a column kept clear for the scrollbar, worked out again when the width or
/// `source` changes.
///
/// A click on a link calls `on_link` with where it goes, as written in the source; following it,
/// or not, is up to the app.
///
/// While the view is focused, Up and Down scroll it a row, PageUp and PageDown a screenful, and
/// Home and End to either end; at the top or bottom, Up or Down moves focus on as usual. Tab
/// moves to its next link and Shift-Tab to the previous one, scrolling it into view and drawing
/// it with the theme's focus mark, and Enter calls `on_link` for it. Shift-Tab from the first
/// link goes back to the view itself, and Tab past the last link, or Shift-Tab from the view,
/// moves focus on as usual. Leaving the view forgets the link it was on.
///
/// Only the rows in view exist, so a long document costs little to show. That also bounds
/// selection: a selection whose start scrolls out of view loses it, so text can be selected
/// only within the rows on screen.
///
/// The view fills its parent's width unless `style` sets one, since its rows are laid out at the
/// width it gets. `focus_ref` is bound to the view, for the app to focus or read, and
/// `autofocus` focuses it once it is mounted. `style` is merged over the view's own and must
/// bound its height for it to scroll; see
/// [`virtual_list`](tuidom_ui::virtual_list).
#[component]
pub fn MarkdownView(
    source: String,
    #[prop(default)] on_link: Callback<String>,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, None);
    let shape = use_shape();
    let mark = derived(move || shape.get().focus);
    let on_link = state(on_link);
    let current = state(None::<usize>);
    let width = state(None::<u16>);
    let frame_ref = focus_ref;
    let list = virtual_list_ref();
    let laid = derived(move || match width.get() {
        Some(width) => markdown_lines(&source.get(), width.saturating_sub(1)),
        None => Vec::new(),
    });
    // Link indices can have gaps where a layout leaves a link out, so Tab steps only through those shown.
    let stops = derived(move || {
        laid.with(|lines: &Vec<MarkdownLine>| {
            let mut stops: Vec<usize> = lines
                .iter()
                .flat_map(|line| &line.links)
                .map(|link| link.index)
                .collect();
            stops.sort_unstable();
            stops.dedup();
            stops
        })
    });
    let url_of = move |index: usize| {
        laid.with(|lines: &Vec<MarkdownLine>| {
            lines
                .iter()
                .flat_map(|line| &line.links)
                .find(|link| link.index == index)
                .map(|link| link.url.clone())
        })
    };
    let follow = move |url: String| {
        if let Some(on_link) = on_link.try_get() {
            on_link.call(url);
        }
    };
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.min_height(Length::Cells(0));
        // Lines are laid out at the width the frame gets, so it cannot size to them.
        frame.width(Length::Percent(100.0));
        frame.merge(&style.get());
        frame
    });

    let rows = Children::new(move || {
        virtual_list(
            move || laid.with(Vec::len),
            move |i| {
                let line = move || {
                    laid.with(|lines: &Vec<MarkdownLine>| lines.get(i).cloned())
                        .unwrap_or_default()
                };
                let spans = dyn_spans(move || {
                    let line = line();
                    let range = current.get().and_then(|index| {
                        line.links
                            .iter()
                            .find(|link| link.index == index)
                            .map(|link| link.range.clone())
                    });
                    marked(&line.spans, range, mark.get())
                })
                .style(row_style());
                boxed()
                    .style(row_style())
                    .child(spans)
                    .on_click(move |ev| {
                        let Some(doc) = frame_ref.document() else {
                            return;
                        };
                        let Some(point) = doc.text_offset_at(ev.x, ev.y) else {
                            return;
                        };
                        if let Some(link) = line().link_at(point.offset) {
                            follow(link.url.clone());
                        }
                    })
                    .into()
            },
        )
        .style(body_style())
        .overscan(2)
        .list_ref(list)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_size_change: move |ev| width.set(Some(ev.width)),
            on_blur: move |_| current.set(None),
            on_key_press: move |ev| {
                let stops = stops.get();
                let at = current.get().filter(|i| stops.contains(i));
                let next = match ev.code {
                    KeyCode::Tab => stops
                        .iter()
                        .find(|&&stop| at.is_none_or(|i| stop > i))
                        .map(|&stop| Some(stop)),
                    KeyCode::BackTab => at.map(|i| stops.iter().rev().find(|&&stop| stop < i).copied()),
                    KeyCode::Enter => {
                        if let Some(url) = at.and_then(url_of) {
                            follow(url);
                            ev.prevent_default();
                            ev.stop_propagation();
                        }
                        return;
                    }
                    code => {
                        let taken = frame_ref
                            .document()
                            .zip(list.node())
                            .is_some_and(|(doc, body)| scroll_by_key(&doc, body, code));
                        if taken {
                            ev.prevent_default();
                            ev.stop_propagation();
                        }
                        return;
                    }
                };
                let Some(next) = next else {
                    return;
                };
                ev.prevent_default();
                ev.stop_propagation();
                current.set(next);
                if let Some(index) = next {
                    let row = laid.with(|lines: &Vec<MarkdownLine>| {
                        lines
                            .iter()
                            .position(|line| line.links.iter().any(|link| link.index == index))
                    });
                    if let Some(row) = row {
                        list.scroll_into_view(row);
                    }
                }
            },
            { rows }
        }
    }
}

/// `spans`, with the bytes `range` of their joined text drawn in `mark`.
fn marked(spans: &[Span], range: Option<Range<usize>>, mark: FocusMark) -> Vec<Span> {
    let Some(range) = range else {
        return spans.to_vec();
    };
    let mut out = Vec::new();
    let mut at = 0;
    for span in spans {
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
            out.push(Span::new(&span.text[from - at..to - at], style));
        }
        at = end;
    }
    out
}

fn focused_link(style: SpanStyle, mark: FocusMark) -> SpanStyle {
    let (fill, text) = match mark {
        FocusMark::Ring | FocusMark::Bar => ("--ring", "--background"),
        FocusMark::Reverse => ("--foreground", "--background"),
        _ => ("--primary", "--primary-foreground"),
    };
    style.background(Color::var(fill)).color(Color::var(text))
}

fn body_style() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.flex_shrink(1.0);
    style.min_height(Length::Cells(0));
    style.overflow_x(Overflow::Clip);
    style
}

fn row_style() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(1));
    style.flex_shrink(0.0);
    style
}
