use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{
    AnchorAxis, AnchorEdge, Border, Color, EdgeInsets, FlexDirection, Position, Sides, Style,
};
use tuidom_ui::{Callback, Signal, View, component, derived, node_ref, state, use_document, view};
use unicode_width::UnicodeWidthStr;

use crate::roving::focus_item;
use crate::theme::{Density, Shape, Surface, Theme, use_shape, use_theme};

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

/// `rows` drawn below `anchor` over everything else, holding the keyboard while mounted. It is at
/// least as wide as `anchor`, and `lift` moves it up over that many of the anchor's bottom rows.
///
/// Up and Down move a highlight in `--accent` over the enabled rows, starting from the first
/// enabled row at or after `initial`. The highlighted row holds focus, so hovering an enabled row
/// highlights it too. Enter or Space, or a click on an enabled row, calls
/// `on_choose` with the row's index; Escape or a press outside calls `on_close`. Left and Right
/// call `on_sideways`, and a pointer move outside the list calls `on_hover_outside` with its
/// position.
#[component]
pub(crate) fn PopupList(
    rows: Vec<PopupRow>,
    anchor: Option<NodeId>,
    #[prop(default)] lift: u16,
    #[prop(default)] initial: usize,
    on_choose: Callback<usize>,
    on_close: Callback<Close>,
    #[prop(default)] on_sideways: Callback<Sideways>,
    #[prop(default)] on_hover_outside: Callback<(i32, i32)>,
) -> View {
    let shape = use_shape();
    let theme = use_theme();
    // Callbacks are not Copy; in signals, every row's handler can share them.
    let on_choose = state(on_choose);
    let on_close = state(on_close);
    let on_sideways = state(on_sideways);
    let on_hover_outside = state(on_hover_outside);
    let choose = move |index: usize| {
        if let Some(on_choose) = on_choose.try_get() {
            on_choose.call(index);
        }
    };
    let close = move |reason: Close| {
        if let Some(on_close) = on_close.try_get() {
            on_close.call(reason);
        }
    };

    let enabled = move |i: usize| rows.get().get(i).is_some_and(|row| !row.disabled);
    let highlight = state(first_enabled(&rows.get(), initial.get()));
    let list = node_ref();
    let step = move |forward: bool| {
        let Some(from) = highlight.get() else {
            return;
        };
        let count = rows.get().len();
        let next = if forward {
            (from + 1..count).find(|&i| enabled(i))
        } else {
            (0..from).rev().find(|&i| enabled(i))
        };
        if let Some(next) = next {
            highlight.set(Some(next));
            focus_item(list, next);
        }
    };
    let widest_detail = derived(move || rows.get().iter().map(|r| r.detail.width()).max());
    let doc = use_document();
    let anchor_width = move || {
        let rect = anchor
            .get()
            .and_then(|anchor| doc.as_ref()?.screen_rect(anchor));
        rect.map_or(0, |rect| usize::from(rect.width))
    };
    // The engine has no minimum width, so the labels are padded out to the anchor's.
    let widest = derived(move || {
        let shape = shape.get();
        let border = if shape.field == Surface::Bordered {
            2
        } else {
            0
        };
        let around = 2 * usize::from(row_padding(&shape)) + border;
        let fill = anchor_width().saturating_sub(around + widest_detail.get().unwrap_or(0));
        let widest = rows.get().iter().map(|r| r.label.width()).max();
        widest.map(|widest| widest.max(fill))
    });
    let frame = derived(move || list_style(anchor.get(), lift.get(), &shape.get(), theme));

    view! {
        box {
            ref: list,
            trap_focus: true,
            style: frame.get(),
            on_press_outside: move |ev| close(Close::PressOutside { x: ev.x, y: ev.y }),
            on_hover_outside: move |ev| {
                if let Some(on_hover_outside) = on_hover_outside.try_get() {
                    on_hover_outside.call((ev.x, ev.y));
                }
            },
            on_key_press: move |ev| {
                match ev.code {
                    KeyCode::Up => step(false),
                    KeyCode::Down => step(true),
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(index) = highlight.get().filter(|&i| enabled(i)) {
                            choose(index);
                        }
                    }
                    KeyCode::Esc => close(Close::Escape),
                    KeyCode::Left | KeyCode::Right => {
                        let side = if ev.code == KeyCode::Left {
                            Sideways::Left
                        } else {
                            Sideways::Right
                        };
                        if let Some(on_sideways) = on_sideways.try_get() {
                            on_sideways.call(side);
                        }
                    }
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            each i, row in rows.get() key = (i, row.clone()) {
                if row.separated {
                    box { style: separator(&shape.get()) }
                },
                box {
                    item: i,
                    focusable: !row.disabled,
                    tab_stop: highlight.get() == Some(i),
                    style: row_style(highlight.get() == Some(i), &shape.get()),
                    on_focus: move |_| highlight.set(Some(i)),
                    on_click: move |_| {
                        if !row.disabled {
                            choose(i);
                        }
                    },
                    text(padded(&row.label, widest.get().unwrap_or(0))) {
                        style: label_text(row.disabled, highlight.get() == Some(i))
                    },
                    text(aligned_right(&row.detail, widest_detail.get().unwrap_or(0))) {
                        style: detail_text(row.disabled, row.muted_detail, highlight.get() == Some(i))
                    },
                }
            },
        }
    }
}

fn first_enabled(rows: &[PopupRow], from: usize) -> Option<usize> {
    let from = from.min(rows.len().saturating_sub(1));
    (from..rows.len())
        .chain(0..from)
        .find(|&i| !rows[i].disabled)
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

/// The list's frame: below the anchor, in the popover colors, with the theme's field surface.
/// Without a border, a row of padding above and below keeps the highlighted row from touching the
/// trigger. The palette is declared on it because a portal mounts it outside any `ThemeScope` its
/// anchor sits in.
fn list_style(
    anchor: Option<NodeId>,
    lift: u16,
    shape: &Shape,
    theme: Option<Signal<Theme>>,
) -> Style {
    let mut style = Style::new();
    if let Some(theme) = theme {
        theme.get().palette.declare_on(&mut style);
    }
    style.stacking_context(true);
    style.selectable(false);
    style.flex_direction(FlexDirection::Column);
    style.background(Color::var("--popover"));
    if let Some(anchor) = anchor {
        style.position(Position::Anchored {
            anchor,
            x: AnchorAxis::new(AnchorEdge::Start, AnchorEdge::Start),
            y: AnchorAxis::new(AnchorEdge::End, AnchorEdge::Start).offset(-i32::from(lift)),
        });
    }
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

/// A row, padded like a field so a select's options line up with it.
fn row_style(highlighted: bool, shape: &Shape) -> Style {
    let mut style = Style::new();
    style.padding(EdgeInsets::symmetric(row_padding(shape), 0));
    if highlighted {
        style.background(Color::var("--accent"));
    }
    style
}

/// How wide a list of `rows` draws when its anchor is narrower, so a trigger can match it.
pub(crate) fn list_width(rows: &[PopupRow], shape: &Shape) -> u16 {
    let label = rows.iter().map(|r| r.label.width()).max().unwrap_or(0);
    let detail = rows.iter().map(|r| r.detail.width()).max().unwrap_or(0);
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
    2 * row_padding(shape) + border
}

fn row_padding(shape: &Shape) -> u16 {
    match shape.density {
        Density::Compact => 0,
        Density::Comfortable => 1,
    }
}

/// A line across the list, drawn as a top border so it takes the theme's charset.
fn separator(shape: &Shape) -> Style {
    let mut style = Style::new();
    style.border(Border::new(shape.border).with_sides(Sides::new(true, false, false, false)));
    style.border_color(Color::var("--border"));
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

fn detail_text(disabled: bool, muted: bool, highlighted: bool) -> Style {
    if muted && !highlighted {
        let mut style = Style::new();
        style.color(Color::var("--muted-foreground"));
        return style;
    }
    label_text(disabled, highlighted)
}
