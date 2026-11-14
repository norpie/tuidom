//! The frame a single-line field draws, and the label above it, shared by the text input and the
//! select trigger.

use tuidom::style::{AlignItems, Border, Color, EdgeInsets, FlexDirection, Sides, Style};
use tuidom_ui::{Children, NodeRef, Signal, View, derived, effect, state, untracked, view};

use crate::theme::{Density, FocusMark, Shape, Surface};

/// What decides a field's frame and text colors.
#[derive(Clone, Default)]
pub(crate) struct FieldLook {
    pub(crate) disabled: bool,
    pub(crate) focused: bool,
    pub(crate) shape: Shape,
}

/// How far a focused flat field's fill moves toward `--ring`.
const FOCUS_TINT: f64 = 0.3;

impl FieldLook {
    fn mark(&self) -> Option<FocusMark> {
        self.focused.then_some(self.shape.focus)
    }

    /// Background and foreground, after the focus mark changes them. A flat field has no edge to
    /// ring, so a ring tints its fill instead.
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
                fill.map(|fill| Color::var(fill).mix(Color::var("--ring"), FOCUS_TINT)),
                Color::var(text),
            ),
            _ => (fill.map(Color::var), Color::var(text)),
        }
    }

    fn edge(&self) -> Color {
        if self.mark() == Some(FocusMark::Ring) {
            Color::var("--ring")
        } else if self.disabled {
            Color::var("--border")
        } else {
            Color::var("--input")
        }
    }

    /// Fill, edge, and padding. Stretched taller than its content, it centers it vertically.
    pub(crate) fn frame(&self) -> Style {
        let mut style = Style::new();
        if let (Some(fill), _) = self.fill_and_text() {
            style.background(fill);
        }
        let padding = match self.shape.density {
            Density::Compact => 0,
            Density::Comfortable => 1,
        };
        style.padding(EdgeInsets::symmetric(padding, 0));
        style.align_items(AlignItems::Center);
        match self.shape.field {
            Surface::Bordered => {
                style.border(Border::new(self.shape.border));
                style.border_color(self.edge());
            }
            Surface::HalfBlock => {
                style.half_block_edges(Sides::new(false, true, false, true));
                if self.mark() == Some(FocusMark::Ring) {
                    style.half_block_inner_color(self.edge());
                }
            }
            Surface::Flat => {}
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

/// `field` under `label` when the label is set, or alone, adding no box, when it is empty. A click
/// on the label focuses `target` unless the field is disabled. `column` is the style of the box
/// holding the two.
pub(crate) fn labeled(
    label: Signal<String>,
    disabled: Signal<bool>,
    target: NodeRef,
    column: Style,
    field: Children,
) -> View {
    // A signal skips equal writes, so renaming the label redraws its text without remounting the
    // field; a derived would rerun the block on every change.
    let has_label = state(untracked(|| !label.get().is_empty()));
    effect(move || has_label.set(!label.get().is_empty()));
    let column = derived(move || labeled_column(&column));
    view! {
        if has_label.get() {
            box {
                style: column.get(),
                box {
                    style: label_row(),
                    on_click: move || {
                        if !disabled.get() {
                            target.focus();
                        }
                    },
                    text(label.get()) { style: label_text(disabled.get()) },
                },
                { field },
            }
        } else {
            { field }
        }
    }
}

fn labeled_column(column: &Style) -> Style {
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
