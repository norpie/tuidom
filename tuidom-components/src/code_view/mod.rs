#[cfg(test)]
mod tests;

use tuidom::spans::Span;
use tuidom::style::{Color, FlexDirection, Length, Overflow, Style};
use tuidom_ui::{
    Callback, Children, View, component, derived, dyn_spans, node_ref, state, view, virtual_list,
    virtual_list_ref,
};

use crate::log_view::scroll_by_key;

/// `count` lines of code, each drawn from the spans `line` returns for its index, with line
/// numbers in a gutter.
///
/// Highlighting is up to the caller: `line` returns a line's text as [`Span`]s, each in its own
/// style, or a single [`Span::plain`] for plain text. A span's colors are expressions, so a
/// highlighter that colors with palette variables such as `--chart-2` follows the theme. `line`
/// runs when a line scrolls into view and again when a signal it read changes.
///
/// Only the lines in view exist, so `count` can be large. Lines do not wrap: one wider than the
/// view is cut at its edge. The gutter is drawn in `--muted-foreground` and cannot be selected,
/// so selecting and copying lines leaves the numbers out; `numbers: false` drops it. While the
/// view is focused, Up and Down scroll it a line, PageUp and PageDown a screenful, and Home and
/// End to either end; at the top or bottom, Up or Down moves focus on as usual.
///
/// `style` is merged over the view's own and must bound its height for it to scroll; see
/// [`virtual_list`](tuidom_ui::virtual_list).
#[component]
pub fn CodeView(
    count: usize,
    line: Callback<usize, Vec<Span>>,
    #[prop(default = true)] numbers: bool,
    #[prop(default)] style: Style,
) -> View {
    let frame_ref = node_ref();
    let list = virtual_list_ref();
    let line = state(line);
    let gutter = derived(move || count.get().max(1).to_string().len());
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });
    let spans_of = move |index: usize| {
        line.try_get()
            .map_or_else(Vec::new, |line| line.call(index))
    };

    let lines = Children::new(move || {
        virtual_list(
            body_style(),
            1,
            2,
            move || count.get(),
            move |i| {
                view! {
                    box {
                        style: row_style(),
                        if numbers.get() {
                            text(format!("{:>width$} ", i + 1, width = gutter.get())) {
                                style: gutter_style()
                            }
                        },
                        { dyn_spans(move || spans_of(i)) }
                    }
                }
            },
        )
        .list_ref(list)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_key_press: move |ev| {
                let taken = frame_ref
                    .document()
                    .zip(list.node())
                    .is_some_and(|(doc, body)| scroll_by_key(&doc, body, ev.code));
                if taken {
                    ev.prevent_default();
                    ev.stop_propagation();
                }
            },
            { lines },
        }
    }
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

fn gutter_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style.selectable(false);
    style.flex_shrink(0.0);
    style
}
