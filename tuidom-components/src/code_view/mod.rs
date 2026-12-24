#[cfg(test)]
mod tests;

use tuidom::event::{KeyCode, WheelAxis};
use tuidom::spans::Span;
use tuidom::style::{Color, FlexDirection, Length, Overflow, Position, Style};
use tuidom_ui::{
    Callback, Children, NodeRef, View, component, derived, dyn_spans, state, view, virtual_list,
    virtual_list_ref,
};

use unicode_width::UnicodeWidthStr;

use crate::autofocus::focus_on_mount;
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
/// view runs past its edge, and the code scrolls sideways under a gutter that stays put, as far
/// as the widest line in view needs. The gutter is drawn in `--muted-foreground` and cannot be
/// selected, so selecting and copying lines leaves the numbers out; `numbers: false` drops it.
/// While the view is focused, Up and Down scroll it a line, PageUp and PageDown a screenful, Home
/// and End to either end, and Left and Right a column sideways, as a sideways wheel does. At an
/// end, an arrow that cannot scroll moves focus on as usual.
///
/// `focus_ref` is bound to the view, for the app to focus or read. `autofocus` focuses it once
/// it is mounted.
///
/// `style` is merged over the view's own and must bound its height for it to scroll; see
/// [`virtual_list`](tuidom_ui::virtual_list).
#[component]
pub fn CodeView(
    count: usize,
    line: Callback<usize, Vec<Span>>,
    #[prop(default = true)] numbers: bool,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, None);
    let frame_ref = focus_ref;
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
    let width_of =
        move |index: usize| -> usize { spans_of(index).iter().map(|span| span.text.width()).sum() };
    let shift = state(0_u16);
    let gutter_cells = move || {
        if numbers.get() {
            gutter.get() as u16 + 1
        } else {
            0
        }
    };
    // How far the code can shift: the widest line in view past the cells left for code.
    let max_shift = move || {
        let Some((doc, body)) = frame_ref.document().zip(list.node()) else {
            return 0;
        };
        let Some(layout) = doc.node(body).and_then(|node| node.layout) else {
            return 0;
        };
        let port = layout.scrollport;
        let top = usize::from(doc.scroll_offset(body).y);
        let rows = top..(top + usize::from(port.height)).min(count.get());
        let widest = rows.map(width_of).max().unwrap_or(0);
        // A vertical scrollbar is drawn over the last column whenever there is anywhere to scroll.
        let bar = u16::from(layout.max_scroll_y > 0);
        let room = usize::from(port.width.saturating_sub(gutter_cells() + bar));
        u16::try_from(widest.saturating_sub(room)).unwrap_or(u16::MAX)
    };
    let shift_by = move |cells: i32| {
        let before = shift.get();
        let after = (i32::from(before) + cells).clamp(0, i32::from(max_shift()));
        shift.set(after as u16);
        after as u16 != before
    };

    let lines = Children::new(move || {
        virtual_list(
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
                        box {
                            style: code_style(),
                            {
                                dyn_spans(move || spans_of(i))
                                    .dyn_style(move || shifted(shift.get(), width_of(i)))
                            }
                        }
                    }
                }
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
            on_key_press: move |ev| {
                let taken = match ev.code {
                    KeyCode::Left => shift_by(-1),
                    KeyCode::Right => shift_by(1),
                    code => frame_ref
                        .document()
                        .zip(list.node())
                        .is_some_and(|(doc, body)| scroll_by_key(&doc, body, code)),
                };
                if taken {
                    ev.prevent_default();
                    ev.stop_propagation();
                }
            },
            on_wheel: move |ev| {
                if ev.axis == WheelAxis::Horizontal {
                    shift_by(-i32::from(ev.delta));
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

fn code_style() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.min_width(Length::Cells(0));
    style.overflow_x(Overflow::Clip);
    style
}

/// The line's text, `width` cells wide, moved left by `shift` cells. Out of flow it would take
/// the code box's width and be cut there, so it is given its own, and the box clips the rest.
fn shifted(shift: u16, width: usize) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(u16::try_from(width).unwrap_or(u16::MAX)));
    style.position(Position::Absolute {
        x: -i32::from(shift),
        y: 0,
    });
    style
}

fn gutter_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style.selectable(false);
    style.flex_shrink(0.0);
    style
}
