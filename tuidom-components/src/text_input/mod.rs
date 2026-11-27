#[cfg(test)]
mod tests;

use tuidom::style::{Color, Length, Position, Style};
use tuidom_ui::{Children, Signal, View, component, derived, node_ref, state, view};

use crate::field::{FieldLook, FieldText, field_column};
use crate::theme::use_shape;

/// A single-line text field bound to `value`: typing writes the caller's signal, and writing the
/// signal updates the field.
///
/// `label`, when set, is drawn in bold above the field, muted while it is disabled, and a click on
/// it focuses the field. `description`, when set, is drawn in `--muted-foreground` below the field,
/// and `error`, when set, takes its place in `--destructive` and marks the field's edge, or tints
/// a flat field's fill, in `--destructive` too; a focus ring still outranks it. Either is cut
/// where its row ends instead of widening it. `placeholder` shows in `--muted-foreground` while
/// the value is empty. `mask` draws every character as the given one, for passwords. `disabled`
/// blocks focus and editing and mutes the text. The frame follows the theme's
/// [`Shape`](crate::Shape): edged in `--input`, which turns `--ring` while focused, and filled
/// with `--input` where the surface has no border. A field with no edge at all tints its fill
/// toward `--ring` while focused instead. It fills its container's width unless `style` sets one,
/// and scrolls a value too long to show. Stretched taller by its container, it keeps its text on
/// the middle row.
///
/// `style` is merged over the field's frame.
#[component]
pub fn TextInput(
    value: Signal<String>,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] placeholder: String,
    mask: Option<char>,
    #[prop(default)] disabled: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let focused = state(false);
    let field = node_ref();
    let look = derived(move || FieldLook {
        disabled: disabled.get(),
        focused: focused.get(),
        invalid: !error.with(String::is_empty),
        shape: shape.get(),
    });
    let frame = derived(move || {
        let mut frame = look.get().frame();
        frame.width(Length::Percent(100.0));
        frame.merge(&style.get());
        frame
    });
    let input_style = derived(move || {
        let mut input = look.get().text();
        input.merge(&overlay());
        input
    });

    let input = Children::new(move || {
        view! {
            box {
                style: frame.get(),
                on_click: move || {
                    if !disabled.get() {
                        field.focus();
                    }
                },
                box {
                    style: line(),
                    if value.get().is_empty() {
                        text(placeholder.get()) { style: placeholder_style() }
                    },
                    input {
                        ref: field,
                        bind_value: value,
                        mask: mask.get(),
                        disabled: disabled.get(),
                        style: input_style.get(),
                        on_focus: move |_| focused.set(true),
                        on_blur: move |_| focused.set(false),
                    },
                },
            }
        }
    });
    field_column(
        FieldText {
            label,
            description,
            error,
        },
        disabled,
        field,
        full_width(),
        input,
    )
}

fn full_width() -> Style {
    let mut style = Style::new();
    style.width(Length::Percent(100.0));
    style
}

/// The one-row strip holding the placeholder and, laid over it, the input.
fn line() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.height(Length::Cells(1));
    style
}

fn placeholder_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}

/// The input covers the whole strip. Out of flow, so a long value scrolls instead of widening the
/// field, and an empty one paints nothing over the placeholder beneath it.
fn overlay() -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Percent(100.0));
    style.height(Length::Cells(1));
    style
}
