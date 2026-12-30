#[cfg(test)]
mod tests;

use tuidom::event::{KeyCode, MouseButton};
use tuidom::style::{Border, Color, EdgeInsets, FlexDirection, Length, Overflow, Sides, Style};
use tuidom_ui::{
    Callback, Children, Derived, Signal, View, component, derived, effect, fragment, node_ref,
    state, untracked, use_document, view,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::field::FieldLook;
use crate::popover::{Popover, PopoverDismiss, PopoverPlacement};
use crate::roving::focus_item;
use crate::theme::{Density, RowHighlight, Shape, Surface, bar_edge, use_shape};

/// One row of a [`PopupList`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub(crate) struct PopupRow {
    pub(crate) label: String,
    /// Drawn after the label, right-aligned with the other rows' details.
    pub(crate) detail: String,
    /// Draws the detail in `--muted-foreground` while the row is not highlighted.
    pub(crate) muted_detail: bool,
    pub(crate) disabled: bool,
    /// Draws a line in `--border` above the row.
    pub(crate) separated: bool,
    /// Draws a bold heading above the row: a blank line, then the heading, the blank line left
    /// out when the row opens the list. A separated row gets its line, then the heading.
    pub(crate) heading: String,
}

/// Where a [`ListBody`] draws the detail column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum DetailAlign {
    /// Right-aligned with the other rows' details.
    #[default]
    Right,
    /// Starting at one column, right after the label column.
    Left,
}

/// Why a [`PopupList`] asked to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Close {
    Escape,
    PressOutside { x: i32, y: i32 },
}

/// Which way Left or Right was pressed in a [`PopupList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sideways {
    Left,
    Right,
}

/// `rows` drawn at `placement` over everything else, holding the keyboard while mounted, or
/// nothing while `placement` is `None`. The list flips when the other side shows more. Placed
/// below or above a node, it is at least as wide as that node. `lift` moves it that many rows
/// up, overlapping a node it opens below when space permits. Past `max_rows` lines it scrolls.
///
/// The rows behave as [`ListBody`]'s, the highlight starting on the first enabled row at or after
/// `initial`. Escape or a press outside calls `on_close`, and a pointer move outside the list
/// calls `on_hover_outside` with its position. An outside press with a button in `pass_through`
/// goes on to its target once `on_close` has unmounted the list.
#[component]
pub(crate) fn PopupList(
    rows: Vec<PopupRow>,
    placement: Option<PopoverPlacement>,
    #[prop(default)] lift: u16,
    #[prop(default)] initial: usize,
    max_rows: Option<u16>,
    on_choose: Callback<usize>,
    on_close: Callback<Close>,
    #[prop(default)] on_sideways: Callback<Sideways>,
    #[prop(default)] on_hover_outside: Callback<(i32, i32)>,
    #[prop(default)] pass_through: Vec<MouseButton>,
) -> View {
    let on_choose = state(on_choose);
    let on_close = state(on_close);
    let on_sideways = state(on_sideways);
    let on_hover_outside = state(on_hover_outside);
    let close = move |reason: Close| {
        if let Some(on_close) = on_close.try_get() {
            on_close.call(reason);
        }
    };
    let highlight = state(first_enabled(&rows.get(), initial.get()));
    let doc = use_document();
    let anchor_width = derived(move || {
        let rect = match placement.get() {
            Some(PopoverPlacement::Below(node) | PopoverPlacement::Above(node)) => {
                doc.as_ref().and_then(|doc| doc.screen_rect(node))
            }
            _ => None,
        };
        rect.map_or(0, |rect| rect.width)
    });

    view! {
        match placement.get() {
            Some(placement) => Popover {
                placement: placement,
                offset: (0, -i32::from(lift.get())),
                pass_through: pass_through.get(),
                on_dismiss: move |reason| close(match reason {
                    PopoverDismiss::Escape => Close::Escape,
                    PopoverDismiss::PressOutside { x, y } => Close::PressOutside { x, y },
                }),
                on_hover_outside: move |point| {
                    if let Some(callback) = on_hover_outside.try_get() {
                        callback.call(point);
                    }
                },
                ListBody {
                    rows: rows.get(),
                    highlight: highlight,
                    min_width: anchor_width.get(),
                    max_rows: max_rows.get(),
                    on_choose: move |index| {
                        if let Some(callback) = on_choose.try_get() {
                            callback.call(index);
                        }
                    },
                    on_sideways: move |side| {
                        if let Some(callback) = on_sideways.try_get() {
                            callback.call(side);
                        }
                    },
                },
            },
            None => {},
        }
    }
}

/// `rows` in a framed column, at least `min_width` columns wide, with `highlight` drawn in
/// `--accent`.
///
/// Every row is one line: line breaks in a label or detail, with the whitespace around them,
/// become one space. With a `max_width`, in columns with the frame and scrollbar column, a list
/// wider than it keeps its labels whole while they fit and gives the details what is left; a
/// label or detail wider than its column is cut and ends in `…`. `detail_align` puts the detail
/// column at the right, or at one column right after the labels.
///
/// The highlighted row is the list's one tab stop. A row taking focus becomes the highlight, so
/// hovering an enabled row highlights it. Up and Down move the highlight and focus over the
/// enabled rows. Enter or Space, or a click on an enabled row, calls `on_choose` with the row's
/// index, and Left and Right call `on_sideways`.
///
/// With more lines than `max_rows`, separators included, the rows scroll inside the frame, which
/// keeps the highlighted row in view and leaves a column at the right for the scrollbar.
///
/// `header` is drawn inside the frame above the rows, and keys pressed in it are left alone.
/// `empty`, when set, is drawn in `--muted-foreground` in place of the rows while there are none.
/// A `filtered` list is typed into: Space is not a pick key, and no row is a tab stop. Without
/// `framed`, the list draws no frame or fill of its own, for a surface that already has one.
///
/// With `keep_focus`, no row takes focus, so focus stays wherever it was, such as an input the
/// list suggests completions for. The pointer moving over an enabled row highlights it instead,
/// a click still picks it, and the keys are the caller's to handle, with [`step_highlight`].
#[component]
pub(crate) fn ListBody(
    rows: Vec<PopupRow>,
    highlight: Signal<Option<usize>>,
    #[prop(default)] min_width: u16,
    #[prop(default)] max_width: Option<u16>,
    #[prop(default)] detail_align: DetailAlign,
    max_rows: Option<u16>,
    #[prop(default)] filtered: bool,
    #[prop(default = true)] framed: bool,
    #[prop(default)] keep_focus: bool,
    #[prop(default)] empty: String,
    on_choose: Callback<usize>,
    #[prop(default)] on_sideways: Callback<Sideways>,
    #[prop(default)] header: Children,
) -> View {
    let shape = use_shape();
    // Callbacks are not Copy; in signals, every row's handler can share them.
    let on_choose = state(on_choose);
    let on_sideways = state(on_sideways);
    let choose = move |index: usize| {
        if let Some(on_choose) = on_choose.try_get() {
            on_choose.call(index);
        }
    };

    let enabled = move |i: usize| rows.get().get(i).is_some_and(|row| !row.disabled);
    let list = node_ref();
    let step = move |forward: bool| {
        if let Some(next) = step_highlight(&rows.get(), highlight, forward) {
            focus_item(list, next);
        }
    };
    let doc = use_document();
    let is_row = move |node| {
        let parent = doc.as_ref().and_then(|doc| doc.parent(node));
        parent.is_some() && parent == list.node()
    };
    let texts = derived(move || {
        rows.get()
            .iter()
            .map(|r| (one_line(&r.label), one_line(&r.detail)))
            .collect::<Vec<_>>()
    });
    let overflows = derived(move || {
        max_rows
            .get()
            .is_some_and(|cap| line_count(&rows.get()) > usize::from(cap))
    });
    // The engine has no minimum width, so the labels are padded out to it. Past `max_width` the
    // label column keeps what it can and the detail column what is left.
    let columns = derived(move || {
        let shape = shape.get();
        let frame = if framed.get() {
            frame_width(&shape)
        } else {
            row_lead(&shape) + row_padding(&shape)
        };
        let around = usize::from(frame) + usize::from(overflows.get());
        let texts = texts.get();
        let detail = texts.iter().map(|t| t.1.width()).max().unwrap_or(0);
        let fill = usize::from(min_width.get()).saturating_sub(around + detail);
        let label = texts.iter().map(|t| t.0.width()).max()?.max(fill);
        let Some(max) = max_width.get() else {
            return Some((label, detail));
        };
        let available = usize::from(max).saturating_sub(around);
        if label + detail <= available {
            return Some((label, detail));
        }
        let label = label.min(available);
        Some((label, available - label))
    });
    let drawn = derived(move || {
        let (label, detail) = columns.get().unwrap_or((0, 0));
        let right = detail_align.get() == DetailAlign::Right;
        texts
            .get()
            .iter()
            .map(|(l, d)| {
                let d = cut(d, detail);
                let d = if right {
                    aligned_right(&d, detail)
                } else {
                    padded(&d, detail)
                };
                (padded(&cut(l, label), label), d)
            })
            .collect::<Vec<_>>()
    });
    let frame = derived(move || {
        if framed.get() {
            list_style(&shape.get())
        } else {
            bare_list_style()
        }
    });
    let scroller = derived(move || scroll_style(max_rows.get().filter(|_| overflows.get())));
    let reveal = move || {
        // The ref filling reruns this; the offset is untracked, or scrolling some other way, as
        // the wheel does, would snap the list back to the highlight.
        let offset = list.node().and_then(|_| untracked(|| list.scroll_offset()));
        let (Some(cap), Some(index), Some(offset)) = (max_rows.get(), highlight.get(), offset)
        else {
            return;
        };
        let line = line_of(&rows.get(), index);
        let top = usize::from(offset.y);
        let target = if line < top {
            line
        } else if line >= top + usize::from(cap) {
            line + 1 - usize::from(cap)
        } else {
            return;
        };
        list.scroll_to(0, u16::try_from(target).unwrap_or(u16::MAX));
    };
    effect(reveal);

    view! {
        box {
            style: frame.get(),
            on_key_press: move |ev| {
                if !is_row(ev.target()) {
                    return;
                }
                match ev.code {
                    KeyCode::Up => step(false),
                    KeyCode::Down => step(true),
                    KeyCode::Char(' ') if filtered.get() => return,
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(index) = highlight.get().filter(|&i| enabled(i)) {
                            choose(index);
                        }
                    }
                    KeyCode::Left | KeyCode::Right => {
                        let side = if ev.code == KeyCode::Left {
                            Sideways::Left
                        } else {
                            Sideways::Right
                        };
                        if let Some(callback) = on_sideways.try_get() {
                            callback.call(side);
                        }
                    }
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            box {
                style: header_style(overflows.get()),
                { header },
            },
            if rows.with(Vec::is_empty) && !empty.with(String::is_empty) {
                box {
                    style: row_style(false, &shape.get()),
                    text(empty.get()) { style: muted() },
                }
            },
            box {
                ref: list,
                style: scroller.get(),
                // Scrolling needs a layout, which the first reveal ran before.
                on_size_change: move || reveal(),
                each i, row in rows.get() key = (i, row.clone()) {
                    if row.separated {
                        box { style: separator(&shape.get()) }
                    },
                    { heading_rows(&rows.get(), i, &shape.get()) },
                    box {
                        "item": i,
                        focusable: !row.disabled && !keep_focus.get(),
                        tab_stop: !filtered.get() && highlight.get() == Some(i),
                        style: row_style(highlight.get() == Some(i), &shape.get()),
                        on_focus: move |_| highlight.set(Some(i)),
                        on_pointer_move: move |_| {
                            if keep_focus.get() && !row.disabled {
                                highlight.set(Some(i));
                            }
                        },
                        on_click: move |_| {
                            if !row.disabled {
                                choose(i);
                            }
                        },
                        text(drawn.with(|d| d.get(i).map(|cells| cells.0.clone()).unwrap_or_default())) {
                            style: label_text(row.disabled, highlight.get() == Some(i))
                        },
                        text(drawn.with(|d| d.get(i).map(|cells| cells.1.clone()).unwrap_or_default())) {
                            style: detail_text(row.disabled, row.muted_detail, highlight.get() == Some(i), &shape.get())
                        },
                    }
                },
            },
        }
    }
}

/// Move `highlight` to the next enabled row after it, or the previous one before it, returning
/// the row it moved to.
pub(crate) fn step_highlight(
    rows: &[PopupRow],
    highlight: Signal<Option<usize>>,
    forward: bool,
) -> Option<usize> {
    let from = highlight.get()?;
    let enabled = |i: &usize| rows.get(*i).is_some_and(|row| !row.disabled);
    let next = if forward {
        (from + 1..rows.len()).find(enabled)
    } else {
        (0..from).rev().find(enabled)
    };
    if next.is_some() {
        highlight.set(next);
    }
    next
}

/// The blank line and heading drawn above row `index`, nothing when it has none.
fn heading_rows(rows: &[PopupRow], index: usize, shape: &Shape) -> View {
    let Some(row) = rows.get(index).filter(|row| !row.heading.is_empty()) else {
        return fragment([]);
    };
    let (text, style) = (row.heading.clone(), row_style(false, shape));
    let heading = view! {
        box {
            style: style.clone(),
            text(text.clone()) { style: heading_text() },
        }
    };
    if row.separated || index == 0 {
        heading
    } else {
        fragment([view! { box { style: blank_line() } }, heading])
    }
}

/// The lines before row `index` itself: its separator line, or its blank line, and heading.
fn lines_above(rows: &[PopupRow], index: usize) -> usize {
    let Some(row) = rows.get(index) else {
        return 0;
    };
    if row.heading.is_empty() {
        usize::from(row.separated)
    } else if row.separated || index == 0 {
        1 + usize::from(row.separated)
    } else {
        2
    }
}

/// The lines `rows` take: each row one, plus what is drawn above it.
fn line_count(rows: &[PopupRow]) -> usize {
    rows.len() + (0..rows.len()).map(|i| lines_above(rows, i)).sum::<usize>()
}

/// The line row `index` is drawn on.
fn line_of(rows: &[PopupRow], index: usize) -> usize {
    let before = index.min(rows.len());
    before + (0..=before).map(|i| lines_above(rows, i)).sum::<usize>()
}

pub(crate) fn first_enabled(rows: &[PopupRow], from: usize) -> Option<usize> {
    let from = from.min(rows.len().saturating_sub(1));
    (from..rows.len())
        .chain(0..from)
        .find(|&i| !rows[i].disabled)
}

/// What a field that opens a list of options shows of the one chosen.
pub(crate) struct Choice {
    /// The selection, `None` also while it is past the end of the options.
    pub(crate) chosen: Derived<Option<usize>>,
    /// The chosen option or else the placeholder, as wide as the widest of them all.
    pub(crate) text: Derived<String>,
    /// The field's text style, muted for the placeholder.
    pub(crate) style: Derived<Style>,
}

pub(crate) fn choice(
    options: Signal<Vec<String>>,
    selected: Signal<Option<usize>>,
    placeholder: Signal<String>,
    look: Derived<FieldLook>,
) -> Choice {
    let widest = derived(move || {
        let widest = options.with(|options| options.iter().map(|o| o.width()).max());
        widest.unwrap_or(0).max(placeholder.with(|p| p.width()))
    });
    let chosen = derived(move || {
        let count = options.with(Vec::len);
        selected.get().filter(|&index| index < count)
    });
    let text = derived(move || {
        let option = chosen
            .get()
            .and_then(|i| options.with(|options| options.get(i).cloned()));
        padded(&option.unwrap_or_else(|| placeholder.get()), widest.get())
    });
    let style = derived(move || match chosen.get() {
        Some(_) => look.get().text(),
        None => muted(),
    });
    Choice {
        chosen,
        text,
        style,
    }
}

/// `options` as list rows, with a check beside the chosen one.
pub(crate) fn option_rows(options: &[String], chosen: Option<usize>) -> Vec<PopupRow> {
    options
        .iter()
        .enumerate()
        .map(|(i, option)| PopupRow {
            label: option.clone(),
            detail: if Some(i) == chosen { " ✓" } else { "  " }.to_string(),
            ..PopupRow::default()
        })
        .collect()
}

/// `label` followed by spaces out to `width` columns.
pub(crate) fn padded(label: &str, width: usize) -> String {
    let fill = width.saturating_sub(label.width());
    format!("{label}{}", " ".repeat(fill))
}

fn aligned_right(text: &str, width: usize) -> String {
    let fill = width.saturating_sub(text.width());
    format!("{}{text}", " ".repeat(fill))
}

/// `text` as one line: each run of whitespace holding a line break becomes one space. Other
/// whitespace, such as the leading spaces that gap a hint from its label, is kept.
fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            run.push(c);
            continue;
        }
        flush_whitespace(&mut line, &mut run);
        line.push(c);
    }
    flush_whitespace(&mut line, &mut run);
    line
}

fn flush_whitespace(line: &mut String, run: &mut String) {
    if run.contains(['\n', '\r']) {
        line.push(' ');
    } else {
        line.push_str(run);
    }
    run.clear();
}

/// `text` cut to at most `width` columns, ending in `…` when it was cut. A wide character is
/// never split, and the column it leaves over is a space.
fn cut(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut cut = String::new();
    let mut used = 0;
    for c in text.chars() {
        // A control character has no width of its own and is drawn as one blank.
        let w = c.width().unwrap_or(1);
        if used + w > width - 1 {
            break;
        }
        cut.push(c);
        used += w;
    }
    cut.push_str(&" ".repeat(width - 1 - used));
    cut.push('…');
    cut
}

/// The list's frame in the popover colors, with the theme's field surface.
/// Without a border, a row of padding above and below keeps the highlighted row from touching the
/// trigger. The surrounding popover declares the palette from the trigger's `ThemeScope`.
fn list_style(shape: &Shape) -> Style {
    let mut style = Style::new();
    style.selectable(false);
    style.flex_direction(FlexDirection::Column);
    style.background(Color::var("--popover"));
    match shape.field {
        Surface::Bordered => {
            style.border(Border::new(shape.border));
            style.border_color(Color::var("--border"));
        }
        Surface::HalfBlock => {
            style.half_block_edges(Sides::new(false, true, false, true));
            style.padding(EdgeInsets::symmetric(0, 1));
        }
        Surface::Flat => style.padding(EdgeInsets::symmetric(0, 1)),
    }
    style
}

fn bare_list_style() -> Style {
    let mut style = Style::new();
    style.selectable(false);
    style.flex_direction(FlexDirection::Column);
    style
}

/// The box holding the rows: capped at `cap` lines and scrolling past them, with a column of
/// padding the scrollbar draws in.
fn scroll_style(cap: Option<u16>) -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    if let Some(cap) = cap {
        style.max_height(Length::Cells(cap));
        style.overflow_y(Overflow::Scroll);
        style.padding(EdgeInsets::new(0, 1, 0, 0));
        style.scrollbar_track_color(Color::var("--muted"));
        style.scrollbar_thumb_color(Color::var("--muted-foreground"));
    }
    style
}

/// A row, padded like a field so a select's options line up with it.
///
/// Under [`RowHighlight::Bar`] the bar sits in the left padding column, or in a column added
/// where there is no padding, so text stays where the fill look puts it.
pub(crate) fn row_style(highlighted: bool, shape: &Shape) -> Style {
    let mut style = Style::new();
    let padding = row_padding(shape);
    if shape.row == RowHighlight::Bar {
        let bar = highlighted.then(|| Color::var("--primary"));
        let insets = EdgeInsets::new(0, padding, 0, padding.saturating_sub(1));
        bar_edge(&mut style, insets, bar);
    } else {
        style.padding(EdgeInsets::symmetric(padding, 0));
    }
    if highlighted {
        style.background(Color::var("--accent"));
    }
    style
}

/// How wide a list of `rows` draws when its anchor is narrower, so a trigger can match it.
pub(crate) fn list_width(rows: &[PopupRow], shape: &Shape) -> u16 {
    let label = rows
        .iter()
        .map(|r| one_line(&r.label).width())
        .max()
        .unwrap_or(0);
    let detail = rows
        .iter()
        .map(|r| one_line(&r.detail).width())
        .max()
        .unwrap_or(0);
    u16::try_from(label + detail)
        .unwrap_or(u16::MAX)
        .saturating_add(frame_width(shape))
}

/// The columns a list takes around a row's text: the row's padding and any border.
fn frame_width(shape: &Shape) -> u16 {
    let border = if shape.field == Surface::Bordered {
        2
    } else {
        0
    };
    row_lead(shape) + row_padding(shape) + border
}

/// The columns before a row's text: its left padding, which holds the bar when there is one.
fn row_lead(shape: &Shape) -> u16 {
    match shape.row {
        RowHighlight::Bar => row_padding(shape).max(1),
        RowHighlight::Fill => row_padding(shape),
    }
}

fn row_padding(shape: &Shape) -> u16 {
    match shape.density {
        Density::Compact => 0,
        Density::Comfortable => 1,
    }
}

/// A line across the list, drawn as a top border so it takes the theme's charset.
pub(crate) fn separator(shape: &Shape) -> Style {
    let mut style = Style::new();
    style.border(Border::new(shape.border).with_sides(Sides::new(true, false, false, false)));
    style.border_color(Color::var("--border"));
    style
}

/// Pads the header's right side by the column the scrolling rows give their scrollbar, so the
/// header's right edge is the rows' content edge.
fn header_style(overflows: bool) -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    if overflows {
        style.padding(EdgeInsets::new(0, 1, 0, 0));
    }
    style
}

pub(crate) fn blank_line() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(1));
    style.flex_shrink(0.0);
    style
}

fn heading_text() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--popover-foreground"));
    style.bold(true);
    style
}

pub(crate) fn muted() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}

fn label_text(disabled: bool, highlighted: bool) -> Style {
    let mut style = Style::new();
    style.color(Color::var(if disabled {
        "--muted-foreground"
    } else if highlighted {
        "--accent-foreground"
    } else {
        "--popover-foreground"
    }));
    style
}

/// A muted detail stays muted on the highlighted row under the bar look, where the text keeps its
/// colors; under the fill look the highlight recolors it.
fn detail_text(disabled: bool, muted: bool, highlighted: bool, shape: &Shape) -> Style {
    if muted && (!highlighted || shape.row == RowHighlight::Bar) {
        let mut style = Style::new();
        style.color(Color::var("--muted-foreground"));
        return style;
    }
    label_text(disabled, highlighted)
}
