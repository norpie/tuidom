//! The frame a single-line field draws, the label above it and the message below it, shared by
//! the text input, the select and the combobox.

use tuidom::style::{
    AlignItems, Border, Color, EdgeInsets, FlexDirection, Length, Overflow, Position, Sides, Style,
};
use tuidom_ui::{Children, NodeRef, Signal, View, derived, effect, state, untracked, view};

use crate::theme::{Density, FocusMark, Shape, Surface, bar_edge};

/// What decides a field's frame and text colors.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct FieldLook {
    pub(crate) disabled: bool,
    pub(crate) focused: bool,
    pub(crate) invalid: bool,
    pub(crate) shape: Shape,
}

/// How far a focused or invalid flat field's fill moves toward `--ring` or `--destructive`.
const TINT: f64 = 0.3;

impl FieldLook {
    /// The focus mark drawn. The bar belongs to flat fields; elsewhere it rings.
    fn mark(&self) -> Option<FocusMark> {
        let mark = match (self.shape.focus, self.shape.field) {
            (FocusMark::Bar, Surface::Flat) => FocusMark::Bar,
            (FocusMark::Bar, _) => FocusMark::Ring,
            (mark, _) => mark,
        };
        self.focused.then_some(mark)
    }

    /// Background and foreground, after the focus mark changes them. A flat field has no edge to
    /// ring or mark invalid, so a ring or an error tints its fill instead.
    fn fill_and_text(&self) -> (Option<Color>, Color) {
        let fill = match self.shape.field {
            Surface::Bordered => None,
            Surface::HalfBlock | Surface::Flat => Some("--input"),
        };
        let text = if self.disabled {
            "--muted-foreground"
        } else {
            "--foreground"
        };
        match (self.mark(), self.shape.field) {
            (Some(FocusMark::Reverse), _) => (
                Some(Color::var(text)),
                Color::var(fill.unwrap_or("--background")),
            ),
            (Some(FocusMark::Ring), Surface::Flat) => (
                fill.map(|fill| Color::var(fill).mix(Color::var("--ring"), TINT)),
                Color::var(text),
            ),
            (_, Surface::Flat) if self.invalid => (
                fill.map(|fill| Color::var(fill).mix(Color::var("--destructive"), TINT)),
                Color::var(text),
            ),
            _ => (fill.map(Color::var), Color::var(text)),
        }
    }

    /// A ring outranks an error, so focus stays visible on an invalid field.
    fn edge(&self) -> Color {
        if self.mark() == Some(FocusMark::Ring) {
            Color::var("--ring")
        } else if self.invalid {
            Color::var("--destructive")
        } else if self.disabled {
            Color::var("--border")
        } else {
            Color::var("--input")
        }
    }

    /// Fill, edge, and padding. It grows to fill its column, so a column stretched taller by its
    /// container stretches the field, which centers its content vertically.
    pub(crate) fn frame(&self) -> Style {
        self.frame_of(false)
    }

    /// [`frame`](Self::frame) for a field of several rows. Flat and comfortable, it has a row of
    /// padding above its text and ends in one drawn as a half block, as opencode's prompt does.
    pub(crate) fn area_frame(&self) -> Style {
        self.frame_of(true)
    }

    fn frame_of(&self, area: bool) -> Style {
        let mut style = Style::new();
        style.flex_grow(1.0);
        if let (Some(fill), _) = self.fill_and_text() {
            style.background(fill);
        }
        let padding = match self.shape.density {
            Density::Compact => 0,
            Density::Comfortable => 1,
        };
        let mut padding = EdgeInsets::symmetric(padding, 0);
        let half_row =
            area && self.shape.field == Surface::Flat && self.shape.density == Density::Comfortable;
        if half_row {
            padding.top = 1;
            padding.bottom = 1;
        }
        if self.shape.field == Surface::Flat && self.shape.focus == FocusMark::Bar {
            let bar = (self.mark() == Some(FocusMark::Bar)).then(|| Color::var("--ring"));
            let mut padding = padding;
            if self.shape.density == Density::Comfortable {
                padding.left = 2;
                padding.right = 2;
            }
            bar_edge(&mut style, padding, bar);
        } else {
            style.padding(padding);
        }
        style.align_items(AlignItems::Center);
        match self.shape.field {
            Surface::Bordered => {
                style.border(Border::new(self.shape.border));
                style.border_color(self.edge());
            }
            Surface::HalfBlock => {
                style.half_block_edges(Sides::new(false, true, false, true));
                if self.mark() == Some(FocusMark::Ring) || self.invalid {
                    style.half_block_inner_color(self.edge());
                }
            }
            Surface::Flat => {
                if half_row {
                    style.half_block_edges(Sides::new(false, false, true, false));
                }
            }
        }
        style
    }

    /// The color of the field's text, and its underline when that is the focus mark.
    pub(crate) fn text(&self) -> Style {
        let mut style = Style::new();
        style.color(self.fill_and_text().1);
        if self.mark() == Some(FocusMark::Underline) {
            style.underline(true);
        }
        style
    }
}

/// The text drawn around a field. Each is left out while empty.
#[derive(Clone, Copy)]
pub(crate) struct FieldText {
    pub(crate) label: Signal<String>,
    pub(crate) description: Signal<String>,
    pub(crate) error: Signal<String>,
}

/// `field` in a column, under its label and over its message: the error, or the description
/// while there is none. The field is always in the column, so text appearing or going never
/// remounts it. A click on the label focuses `target` unless the field is disabled. `column` is
/// the column's style.
pub(crate) fn field_column(
    text: FieldText,
    disabled: Signal<bool>,
    target: NodeRef,
    column: Style,
    field: Children,
) -> View {
    let FieldText {
        label,
        description,
        error,
    } = text;
    let message = derived(move || {
        let error = error.get();
        if error.is_empty() {
            (description.get(), false)
        } else {
            (error, true)
        }
    });
    let has_label = present(move || !label.get().is_empty());
    let has_message = present(move || !message.get().0.is_empty());
    let column = derived(move || field_column_style(&column));
    view! {
        box {
            style: column.get(),
            if has_label.get() {
                box {
                    style: label_row(),
                    on_click: move || {
                        if !disabled.get() {
                            target.focus();
                        }
                    },
                    text(label.get()) { style: label_text(disabled.get()) },
                }
            },
            { field },
            if has_message.get() {
                box {
                    style: message_row(),
                    text(message.get().0) { style: message_text(message.get().1) },
                }
            },
        }
    }
}

/// Whether `test` holds, as a signal. A signal skips equal writes, so a change to the text that
/// keeps it non-empty redraws the text without rebuilding its row; a derived would rerun the
/// block on every change.
fn present(test: impl Fn() -> bool + Send + Sync + 'static) -> Signal<bool> {
    let present = state(untracked(&test));
    effect(move || present.set(test()));
    present
}

fn field_column_style(column: &Style) -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.merge(column);
    style
}

fn label_row() -> Style {
    let mut style = Style::new();
    style.selectable(false);
    style
}

fn label_text(disabled: bool) -> Style {
    let mut style = Style::new();
    style.bold(true);
    style.color(Color::var(if disabled {
        "--muted-foreground"
    } else {
        "--foreground"
    }));
    style
}

/// One row, clipped. Its text is out of flow, so a message longer than the field is cut at the
/// field's width instead of widening the column.
fn message_row() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(1));
    style.overflow_x(Overflow::Clip);
    style.selectable(false);
    style
}

fn message_text(error: bool) -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.color(Color::var(if error {
        "--destructive"
    } else {
        "--muted-foreground"
    }));
    style
}
