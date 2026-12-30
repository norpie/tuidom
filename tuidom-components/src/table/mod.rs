#[cfg(test)]
mod tests;

use std::collections::HashSet;

use tuidom::event::{DragEvent, DragPhase, MouseButton};
use tuidom::spans::Span;
use tuidom::style::{Border, Color, FlexDirection, Length, Overflow, ScrollbarShow, Sides, Style};
use tuidom::virtualize::Window;
use tuidom_ui::{
    Callback, Children, NodeRef, Signal, View, component, derived, dyn_spans, dyn_text, effect,
    fragment, node_ref, on_cleanup, on_mount, state, use_document, view, virtual_grid,
    virtual_grid_ref,
};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::autofocus::focus_on_mount;
use crate::keys::{ListKeys, matches, resolve};
use crate::label::LabelTone;
use crate::list::{list_style, row_style, watch_reach_end};
use crate::marking::{GUTTER, Marking, gutter, gutter_style};
use crate::popup_list::padded;
use crate::theme::{RowHighlight, Shape, use_shape};

/// One column of a [`Table`]: the `title` in its header, its `width` in cells, whether the
/// table can be sorted by it, and whether it grows into the room the other columns leave.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Column {
    /// The text in the column's header.
    pub title: String,
    /// How many cells the column takes. Text wider than that is cut short with `…`.
    pub width: u16,
    /// Whether a click on the title or the sort keys can sort the table by this column.
    pub sortable: bool,
    /// Whether the column takes the room the columns leave in a table wider than they are, with
    /// `width` as its minimum.
    pub grow: bool,
}

impl Column {
    /// A column titled `title`, `width` cells wide, that the table cannot be sorted by.
    pub fn new(title: impl Into<String>, width: u16) -> Self {
        Column {
            title: title.into(),
            width,
            sortable: false,
            grow: false,
        }
    }

    /// Lets the table be sorted by this column.
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Makes the column take the room left in a table wider than its columns, `width` being the
    /// narrowest it gets. Several growing columns share the room evenly.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
}

/// Which column a [`Table`] is sorted by, and in which direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sort {
    /// The sorted column's index in the table's columns.
    pub column: usize,
    /// Largest first, rather than smallest.
    pub descending: bool,
}

/// A scrolling table of `count` rows under a header naming its `columns`, with one row
/// selected: `selected` is that index, read and written.
///
/// `cell` gives the text at a row and column index. Only the cells in view exist, so `count` and
/// the number of columns can be large; a cell's text is asked for when it scrolls into view, and
/// again when a signal it read changes. Columns are separated by a line in `--border`, and a line
/// under the bold header divides it from the rows. The header stays put while the rows scroll,
/// and follows them sideways when the columns are wider than the table. Selecting, scrolling and
/// activating work as in a [`List`](crate::List), including scrolling to a selection the app
/// writes, and Left and Right scroll a column at a time.
/// Given `marked`, rows are marked as a list's are, the marks drawn in a column before the first,
/// which scrolls sideways with the rest.
///
/// Given `sort`, the sorted column's title ends in `▲`, or `▼` while descending. A click on a
/// sortable column's title sorts by it, smallest first, or flips the direction when it is already
/// the sorted column. While focused, `s` moves the sort to the next sortable column, wrapping
/// around, and Shift-`s` flips its direction. The table only shows and changes the sort: `cell`
/// and `count` give the rows in the sorted order, and since `selected` and `marked` are row
/// indices, keeping them on the same rows across a new order is the app's to do.
///
/// Given `widths`, the columns can be resized by dragging the line after each title in the
/// header, down to three cells, the last one by a line after its title. Column `i` is then
/// `widths[i]` cells wide, or its own width while `widths` is shorter, and a drag writes the new
/// width there. A growing column's width there is its minimum, and a drag starts from the width
/// it shows.
///
/// A column made to [`grow`](Column::grow) fills the table's width, less a cell at the right
/// kept for the scrollbar and the last resize line; in a table narrower than the columns, it is
/// its own width and the rows scroll sideways as they do without one.
///
/// The keys named here are the defaults: `keys`, or a [`ListKeys`] provided by an enclosing
/// scope, binds others.
///
/// `row_tone` gives a row's text a [`LabelTone`] while the row is not selected, a status such as
/// `Warning` or a stale row `Muted`; it is asked as `cell` is, and the default leaves every row
/// plain.
///
/// `cell_spans` gives a cell as [`Span`]s, each in a style of its own, for a cell drawn in
/// several colours; where it gives none, the cell is `cell`'s text, so an app can give spans for
/// one column and text for the rest. It is asked as `cell` is, and the spans are cut and padded
/// to the column as text is. On the selected row their colours and backgrounds are dropped, so
/// the row draws in the selection's colours. Either callback may be left out.
///
/// `on_reach_end` and `end_within` say when the rows come within that many rows of the end, as
/// in a list.
///
/// `focus_ref` and `autofocus` are as a list's.
///
/// `style` is merged over the table's own and must bound its height, as a list's must.
#[component]
pub fn Table(
    columns: Vec<Column>,
    count: usize,
    #[prop(default)] cell: Callback<(usize, usize), String>,
    #[prop(default)] cell_spans: Callback<(usize, usize), Vec<Span>>,
    selected: Signal<usize>,
    #[prop(default)] on_activate: Callback<usize>,
    #[prop(default)] marked: Option<Signal<HashSet<usize>>>,
    #[prop(default)] sort: Option<Signal<Option<Sort>>>,
    #[prop(default)] widths: Option<Signal<Vec<u16>>>,
    #[prop(default)] keys: Option<ListKeys>,
    #[prop(default)] row_tone: Callback<usize, LabelTone>,
    #[prop(default)] on_reach_end: Callback<()>,
    #[prop(default)] end_within: usize,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, None);
    let keys = resolve(keys);
    let row_tone = state(row_tone);
    let tone_at = move |row: usize| {
        row_tone
            .try_get()
            .map(|tone| tone.call(row))
            .unwrap_or_default()
    };
    let shape = use_shape();
    let focused = state(false);
    let marking = Marking::new(marked);
    let frame_ref = focus_ref;
    let header = node_ref();
    let grid = virtual_grid_ref();
    // Callbacks are not Copy; in a signal, every cell's binding can share it.
    let cell = state(cell);
    let text_at = move |row: usize, column: usize| {
        cell.try_get()
            .map(|cell| cell.call((row, column)))
            .unwrap_or_default()
    };
    let cell_spans = state(cell_spans);
    let styled_at = move |row: usize, column: usize| {
        cell_spans
            .try_get()
            .map(|cell| cell.call((row, column)))
            .unwrap_or_default()
    };
    // The columns with any width the app keeps in `widths` in place of their own.
    let own = derived(move || {
        let mut laid_out = columns.get();
        if let Some(widths) = widths.get() {
            widths.with(|widths| {
                for (column, &width) in laid_out.iter_mut().zip(widths) {
                    column.width = width;
                }
            });
        }
        laid_out
    });
    let viewport = state(0u16);
    let lead = move || u16::from(shape.get().row == RowHighlight::Bar);
    // As drawn: the growing columns share the room left, less the bar's column and a cell kept
    // free at the right, where the body's scrollbar draws over the rows.
    let laid_out = derived(move || {
        let room = viewport.get().saturating_sub(lead() + 1);
        grown(own.get(), marking.enabled(), room)
    });
    let width_of =
        move |column: usize| laid_out.with(|columns| columns.get(column).map_or(0, |c| c.width));
    // The width a drag started from, and the column it resizes.
    let resizing = state(None::<(usize, u16)>);
    let resize = move |column: usize, ev: &DragEvent| {
        let Some(widths) = widths.get() else {
            return;
        };
        if ev.phase == DragPhase::End {
            resizing.set(None);
            return;
        }
        let start = match resizing.get() {
            Some((resized, start)) if resized == column => start,
            _ => {
                let start = width_of(column);
                resizing.set(Some((column, start)));
                start
            }
        };
        let moved = ev.x - ev.origin_x;
        let next = (i32::from(start) + moved).clamp(i32::from(MIN_WIDTH), i32::from(u16::MAX));
        let next = u16::try_from(next).unwrap_or(MIN_WIDTH);
        let own = own.get();
        widths.update(|widths| {
            if widths.len() < own.len() {
                widths.extend(own[widths.len()..].iter().map(|c| c.width));
            }
            if let Some(width) = widths.get_mut(column) {
                *width = next;
            }
        });
    };
    let title_of = move |column: usize| {
        columns.with(|columns| {
            columns
                .get(column)
                .map(|c| c.title.clone())
                .unwrap_or_default()
        })
    };
    let sorted = move |column: usize| {
        sort.get()
            .and_then(|sort| sort.get())
            .filter(|sort| sort.column == column)
    };
    // Whether the sort changed, so a key that cannot sort is left to bubble.
    let resort = move |change: SortChange| {
        let Some(sort) = sort.get() else {
            return false;
        };
        match sorted_by(&columns.get(), sort.get(), change) {
            Some(next) => {
                sort.set(Some(next));
                true
            }
            None => false,
        }
    };
    let spans = derived(move || grid_widths(&laid_out.get(), marking.enabled()));
    let width = derived(move || {
        let handle = u16::from(widths.get().is_some());
        spans
            .with(|spans| total_width(spans))
            .saturating_add(handle)
            .saturating_add(lead())
    });
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });

    let select = move |index: usize| {
        selected.set(index);
        grid.scroll_row_into_view(index);
    };
    let page = move || {
        let body = frame_ref
            .document()
            .zip(grid.node())
            .and_then(|(doc, body)| doc.node(body)?.layout);
        usize::from(body.map_or(1, |layout| layout.scrollport.height).max(1))
    };
    // Whether the rows moved, so a key that cannot scroll further is left to focus navigation.
    let scroll_sideways = move |step: Sideways| {
        let Some((doc, body)) = frame_ref.document().zip(grid.node()) else {
            return false;
        };
        let offset = doc.scroll_offset(body);
        let Some(x) = spans.with(|spans| stepped(spans, offset.x, step)) else {
            return false;
        };
        if let Err(err) = doc.scroll_to(body, x, offset.y) {
            tracing::warn!(?body, "table cannot scroll sideways: {err}");
        }
        doc.scroll_offset(body).x != offset.x
    };

    // Scroll events do not bubble, so the header follows the body through a listener on the
    // body's own scroll container.
    on_mount(move || {
        let (Some(doc), Some(body)) = (use_document(), grid.node()) else {
            return;
        };
        match doc.on_scroll(body, move |ev| header.scroll_to(ev.x, 0)) {
            Ok(handle) => on_cleanup(move || {
                doc.remove_listener(handle);
            }),
            Err(err) => tracing::warn!(?body, "table header cannot follow its rows: {err}"),
        }
    });
    // As in a list, the ref keeps a row appended with its selection for the grid's next count.
    on_mount(move || {
        effect(move || {
            grid.scroll_row_into_view(selected.get());
        })
    });

    watch_reach_end(move || grid.node(), count, || 1, end_within, on_reach_end);

    let body = Children::new(move || {
        virtual_grid(
            move || count.get(),
            move || spans.get(),
            move |row, column| {
                let content = dyn_spans(move || {
                    let width = width_of(column);
                    let styled = styled_at(row, column);
                    if styled.is_empty() {
                        return vec![Span::plain(fit(&text_at(row, column), width))];
                    }
                    // Only a cell with colours of its own follows the selection.
                    let colored = styled
                        .iter()
                        .any(|span| span.style.color.is_some() || span.style.background.is_some());
                    let mut fitted = fit_spans(styled, width);
                    if colored && selected.get() == row {
                        for span in &mut fitted {
                            span.style.color = None;
                            span.style.background = None;
                        }
                    }
                    fitted
                });
                if column == 0 {
                    let mark = dyn_text(move || {
                        let mark = if marking.enabled() {
                            gutter(marking.is_marked(&row))
                        } else {
                            ""
                        };
                        mark.to_string()
                    })
                    .style(gutter_style());
                    return fragment([mark.into(), content.into()]);
                }
                let line = dyn_text(move || separator(&shape.get())).style(border_text());
                fragment([line.into(), content.into()])
            },
        )
        .style(body_style())
        .overscan(2)
        .row(move |i, cells| {
            view! {
                box {
                    style: row_style(selected.get() == i, focused.get(), 1, tone_at(i), shape.get().row),
                    on_click: move |ev| {
                        marking.clicked(selected.get(), i, ev.modifiers, Some);
                        select(i);
                        frame_ref.focus();
                    },
                    on_mouse_down: move |ev| {
                        if ev.button == MouseButton::Right {
                            select(i);
                            frame_ref.focus();
                        }
                    },
                    { cells }
                }
            }
        })
        .grid_ref(grid)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_focus: move |_| focused.set(true),
            on_blur: move |_| focused.set(false),
            on_size_change: move |ev| viewport.set(ev.width),
            on_key_press: move |ev| {
                let keys = keys.get();
                let (code, modifiers) = (ev.code, ev.modifiers);
                let sideways = if matches(&keys.scroll_left, code, modifiers) {
                    Some(Sideways::Left)
                } else if matches(&keys.scroll_right, code, modifiers) {
                    Some(Sideways::Right)
                } else {
                    None
                };
                if let Some(step) = sideways {
                    if scroll_sideways(step) {
                        ev.prevent_default();
                        ev.stop_propagation();
                    }
                    return;
                }
                let change = if matches(&keys.sort_next, code, modifiers) {
                    Some(SortChange::Next)
                } else if matches(&keys.sort_flip, code, modifiers) {
                    Some(SortChange::Flip)
                } else {
                    None
                };
                if let Some(change) = change {
                    if resort(change) {
                        ev.prevent_default();
                        ev.stop_propagation();
                    }
                    return;
                }
                let count = count.get();
                if count == 0 {
                    return;
                }
                let last = count - 1;
                let current = selected.get().min(last);
                if let Some((step, extend)) = keys.movement(code, modifiers) {
                    let Some(next) = step.apply(current, last, page()) else {
                        return;
                    };
                    marking.moved(current, next, extend, Some);
                    select(next);
                } else if matches(&keys.activate, code, modifiers) {
                    on_activate.call(current);
                } else if !keys.mark_key(code, modifiers).is_some_and(|key| {
                    marking.key(key, Some(current), || (0..count).collect())
                }) {
                    return;
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            box {
                ref: header,
                style: header_style(&shape.get()),
                on_scroll: move |ev| {
                    // Scrolled on its own, by a wheel over it: take the body along.
                    if let (Some(doc), Some(body)) = (frame_ref.document(), grid.node()) {
                        let _ = doc.scroll_to(body, ev.x, doc.scroll_offset(body).y);
                    }
                },
                box {
                    style: {
                        let mut row = Style::new();
                        row.width(Length::Cells(width.get()));
                        row.flex_shrink(0.0);
                        row
                    },
                    if shape.get().row == RowHighlight::Bar {
                        text(" ")
                    },
                    box { style: header_lead(grid.column_window()) },
                    each _, c in grid.column_window().map_or(0..0, |window| window.items) key = c {
                        if c > 0 {
                            box {
                                on_drag: move |ev| resize(c - 1, ev),
                                text(separator(&shape.get())) { style: border_text() },
                            }
                        } else if marking.enabled() {
                            text(" ".repeat(usize::from(GUTTER)))
                        },
                        box {
                            on_click: move |_| {
                                resort(SortChange::By(c));
                                frame_ref.focus();
                            },
                            text(heading(&title_of(c), width_of(c), sorted(c))) { style: title() },
                        },
                        if widths.get().is_some() && c + 1 == columns.with(Vec::len) {
                            box {
                                on_drag: move |ev| resize(c, ev),
                                text(shape.get().border.left.to_string()) { style: border_text() },
                            }
                        },
                    },
                },
            },
            { body }
        }
    }
}

const SEPARATOR_WIDTH: u16 = 3;

/// Narrowest a drag makes a column: room for a character and `…`, or for the sort's arrow.
const MIN_WIDTH: u16 = 3;

#[derive(Clone, Copy)]
enum SortChange {
    /// By this column, or the other way round if already sorted by it.
    By(usize),
    /// By the next sortable column, wrapping around.
    Next,
    /// The other way round.
    Flip,
}

/// The sort after `change`, or `None` when it changes nothing.
fn sorted_by(columns: &[Column], current: Option<Sort>, change: SortChange) -> Option<Sort> {
    let ascending = |column| Sort {
        column,
        descending: false,
    };
    let flipped = |sort: Sort| Sort {
        descending: !sort.descending,
        ..sort
    };
    match change {
        SortChange::By(column) if !columns.get(column)?.sortable => None,
        SortChange::By(column) => Some(match current {
            Some(sort) if sort.column == column => flipped(sort),
            _ => ascending(column),
        }),
        SortChange::Next => {
            let after = current.map_or(0, |sort| sort.column + 1);
            let next = (after..columns.len())
                .chain(0..after)
                .find(|&c| columns[c].sortable)?;
            Some(ascending(next))
        }
        SortChange::Flip => current.map(flipped),
    }
}

/// A column's title in exactly `width` columns, ending in the sort's arrow while it is sorted
/// by, the title cut shorter to make room.
fn heading(title: &str, width: u16, sort: Option<Sort>) -> String {
    let Some(sort) = sort.filter(|_| width >= 2) else {
        return fit(title, width);
    };
    let arrow = if sort.descending { "▼" } else { "▲" };
    let room = width - 2;
    let title = if title.width() <= usize::from(room) {
        title.to_string()
    } else {
        fit(title, room)
    };
    padded(&format!("{title} {arrow}"), usize::from(width))
}

/// Each column's width in the grid: its own, plus the separator before it after the first, or
/// the mark column before the first.
fn grid_widths(columns: &[Column], marking: bool) -> Vec<u16> {
    columns
        .iter()
        .enumerate()
        .map(|(c, column)| {
            let lead = match c {
                0 if marking => GUTTER,
                0 => 0,
                _ => SEPARATOR_WIDTH,
            };
            column.width.saturating_add(lead)
        })
        .collect()
}

/// `columns` with `room` cells shared among the growing ones beyond what all of them take,
/// evenly, the first ones taking what does not divide.
fn grown(mut columns: Vec<Column>, marking: bool, room: u16) -> Vec<Column> {
    let growing = columns.iter().filter(|c| c.grow).count();
    let Ok(growing) = u16::try_from(growing) else {
        return columns;
    };
    let taken = total_width(&grid_widths(&columns, marking));
    let left = room.saturating_sub(taken);
    if growing == 0 || left == 0 {
        return columns;
    }
    let (share, mut extra) = (left / growing, left % growing);
    for column in columns.iter_mut().filter(|c| c.grow) {
        let bonus = u16::from(extra > 0);
        extra = extra.saturating_sub(1);
        column.width = column.width.saturating_add(share + bonus);
    }
    columns
}

fn total_width(widths: &[u16]) -> u16 {
    widths.iter().fold(0, |sum, &w| sum.saturating_add(w))
}

/// A column-wise scroll of the rows.
#[derive(Clone, Copy)]
enum Sideways {
    Left,
    Right,
}

/// Where a step scrolls the rows from `x`: right, to the start of the column after the one at
/// the left edge; left, back to the start of that column when it is cut, else the one before.
fn stepped(widths: &[u16], x: u16, step: Sideways) -> Option<u16> {
    let mut starts = Vec::with_capacity(widths.len());
    let mut start: u16 = 0;
    for &width in widths {
        starts.push(start);
        start = start.saturating_add(width);
    }
    let first = starts.iter().rposition(|&start| start <= x)?;
    match step {
        Sideways::Right => starts.get(first + 1).copied(),
        Sideways::Left if starts[first] < x => Some(starts[first]),
        Sideways::Left => first.checked_sub(1).map(|previous| starts[previous]),
    }
}

/// `text` in exactly `width` columns: padded, or cut short with `…`.
fn fit(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if text.width() <= width {
        return padded(text, width);
    }
    let Some(room) = width.checked_sub(1) else {
        return String::new();
    };
    let mut cut = String::new();
    let mut used = 0;
    for ch in text.chars() {
        // A control character has no width of its own and is drawn as one blank.
        let w = ch.width().unwrap_or(1);
        if used + w > room {
            break;
        }
        cut.push(ch);
        used += w;
    }
    cut.push('…');
    padded(&cut, width)
}

/// `spans` in exactly `width` columns: padded, or cut short with `…` in the style of the span
/// it cuts.
fn fit_spans(spans: Vec<Span>, width: u16) -> Vec<Span> {
    let width = usize::from(width);
    let total: usize = spans.iter().map(|span| span.text.width()).sum();
    if total <= width {
        let mut spans = spans;
        if total < width {
            spans.push(Span::plain(" ".repeat(width - total)));
        }
        return spans;
    }
    let Some(room) = width.checked_sub(1) else {
        return Vec::new();
    };
    let mut fitted = Vec::new();
    let mut used = 0;
    for span in spans {
        let mut cut = String::new();
        let mut full = false;
        for ch in span.text.chars() {
            // A control character has no width of its own and is drawn as one blank.
            let w = ch.width().unwrap_or(1);
            if used + w > room {
                full = true;
                break;
            }
            cut.push(ch);
            used += w;
        }
        if full {
            cut.push('…');
            used += 1;
            fitted.push(Span::new(cut, span.style));
            break;
        }
        fitted.push(Span::new(cut, span.style));
    }
    if used < width {
        fitted.push(Span::plain(" ".repeat(width - used)));
    }
    fitted
}

fn separator(shape: &Shape) -> String {
    format!(" {} ", shape.border.left)
}

fn border_text() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--border"));
    style
}

fn title() -> Style {
    let mut style = Style::new();
    style.bold(true);
    style
}

/// The space of the header's columns before the grid's column window.
fn header_lead(window: Option<Window>) -> Style {
    let lead = window.map_or(0, |window| window.lead);
    let mut style = Style::new();
    style.width(Length::Cells(u16::try_from(lead).unwrap_or(u16::MAX)));
    style.flex_shrink(0.0);
    style
}

/// The header scrolls only to follow the body, so it shows no bar of its own.
fn header_style(shape: &Shape) -> Style {
    let mut style = Style::new();
    style.flex_shrink(0.0);
    style.overflow_x(Overflow::Scroll);
    style.scrollbar_show(ScrollbarShow::Never);
    style.border(Border::new(shape.border).with_sides(Sides::new(false, false, true, false)));
    style.border_color(Color::var("--border"));
    style
}

fn body_style() -> Style {
    let mut style = list_style();
    style.overflow_x(Overflow::Scroll);
    style
}
