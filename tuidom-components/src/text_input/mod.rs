#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{
    AlignItems, Color, EdgeInsets, FlexDirection, FlexGap, Length, Overflow, Position, Style,
    TextWrap,
};
use tuidom_ui::{
    Callback, Children, Signal, View, component, derived, node_ref, state, use_context, view,
};

use crate::field::{FieldLook, FieldText, field_column};
use crate::modal::FormSubmit;
use crate::scrollable::bar_colors;
use crate::theme::{Density, use_shape};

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
/// Enter calls `on_submit`, then the `on_submit` of the [`Modal`](crate::Modal) the field is in,
/// if any, and is not typed into the value.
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
    #[prop(default)] on_submit: Callback<()>,
    #[prop(default)] style: Style,
) -> View {
    text_field(TextField {
        value,
        text: FieldText {
            label,
            description,
            error,
        },
        placeholder,
        mask,
        rows: None,
        max_rows: state(0),
        footer: Children::default(),
        wrap: state(false),
        submit: Some(Submit {
            on_submit: state(on_submit),
            enabled: state(true),
        }),
        disabled,
        style,
    })
}

/// How a field submits: plain Enter, while `enabled`, calls `on_submit` and then the enclosing
/// form's.
#[derive(Clone, Copy)]
pub(crate) struct Submit {
    pub(crate) on_submit: Signal<Callback<()>>,
    pub(crate) enabled: Signal<bool>,
}

/// What a [`TextInput`] or a [`TextArea`](crate::TextArea) is built from. `rows`, when set, makes
/// it a multiline area that tall, and `wrap` wraps that area's lines. A `max_rows` above `rows`
/// lets the area grow with its lines up to that many rows, and `footer` is drawn inside the frame
/// under it.
pub(crate) struct TextField {
    pub(crate) value: Signal<String>,
    pub(crate) text: FieldText,
    pub(crate) placeholder: Signal<String>,
    pub(crate) mask: Signal<Option<char>>,
    pub(crate) rows: Option<Signal<u16>>,
    pub(crate) max_rows: Signal<u16>,
    pub(crate) footer: Children,
    pub(crate) wrap: Signal<bool>,
    /// `None` leaves Enter alone, as [`NumberInput`](crate::NumberInput) handles it itself.
    pub(crate) submit: Option<Submit>,
    pub(crate) disabled: Signal<bool>,
    pub(crate) style: Signal<Style>,
}

pub(crate) fn text_field(field: TextField) -> View {
    let TextField {
        value,
        text,
        placeholder,
        mask,
        rows,
        max_rows,
        footer,
        wrap,
        submit,
        disabled,
        style,
    } = field;
    let form = use_context::<FormSubmit>();
    let shape = use_shape();
    let focused = state(false);
    let input = node_ref();
    let error = text.error;
    let look = derived(move || FieldLook {
        disabled: disabled.get(),
        focused: focused.get(),
        invalid: !error.with(String::is_empty),
        shape: shape.get(),
    });
    let frame = derived(move || {
        let mut frame = if rows.is_some() {
            look.get().area_frame()
        } else {
            look.get().frame()
        };
        frame.width(Length::Percent(100.0));
        if rows.is_some() {
            frame.flex_direction(FlexDirection::Column);
            frame.align_items(AlignItems::Stretch);
            if shape.get().density == Density::Comfortable {
                frame.gap(FlexGap::new(1, 0));
            }
        }
        frame.merge(&style.get());
        frame
    });
    let growing = derived(move || rows.is_some_and(|rows| max_rows.get() > rows.get()));
    let area = derived(move || area(rows.map(|rows| rows.get())));
    let input_style = derived(move || {
        let look = look.get();
        let mut style = look.text();
        if growing.get() {
            let rows = rows.map_or(1, |rows| rows.get());
            style.merge(&in_flow(rows, max_rows.get()));
        } else {
            style.merge(&overlay());
        }
        if rows.is_some() {
            // The column the bar is drawn in, kept whether or not it shows, so the lines do
            // not rewrap as it comes and goes.
            style.padding(EdgeInsets::new(0, 1, 0, 0));
            style.overflow_y(Overflow::Scroll);
            bar_colors(&mut style, look.focused, look.shape.focus);
        }
        if wrap.get() {
            style.text_wrap(TextWrap::Wrap);
        }
        style
    });

    let field = Children::new(move || {
        view! {
            box {
                style: frame.get(),
                on_click: move || {
                    if !disabled.get() {
                        input.focus();
                    }
                },
                box {
                    style: area.get(),
                    if value.get().is_empty() {
                        text(placeholder.get()) { style: placeholder_style(growing.get()) }
                    },
                    input {
                        ref: input,
                        bind_value: value,
                        multiline: rows.is_some(),
                        mask: mask.get(),
                        disabled: disabled.get(),
                        style: input_style.get(),
                        on_focus: move |_| focused.set(true),
                        on_blur: move |_| focused.set(false),
                        on_key_press: move |ev| {
                            let Some(submit) = &submit else { return };
                            if ev.code != KeyCode::Enter
                                || !ev.modifiers.is_empty()
                                || !submit.enabled.get()
                            {
                                return;
                            }
                            ev.prevent_default();
                            ev.stop_propagation();
                            submit.on_submit.get().call(());
                            if let Some(form) = &form {
                                form.0.get().call(());
                            }
                        },
                    },
                },
                { footer },
            }
        }
    });
    field_column(text, disabled, input, full_width(), field)
}

fn full_width() -> Style {
    let mut style = Style::new();
    style.width(Length::Percent(100.0));
    style
}

/// The strip holding the placeholder and, laid over it, the input: one row, or `rows` at least,
/// growing with the frame when its container stretches it.
fn area(rows: Option<u16>) -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    match rows {
        Some(rows) => style.min_height(Length::Cells(rows)),
        None => style.height(Length::Cells(1)),
    }
    style
}

fn placeholder_style(growing: bool) -> Style {
    let mut style = Style::new();
    if growing {
        style.position(Position::Absolute { x: 0, y: 0 });
    }
    style.color(Color::var("--muted-foreground"));
    style
}

/// The input covers the whole strip. Out of flow, so a long value scrolls instead of growing the
/// field, and an empty one paints nothing over the placeholder beneath it.
fn overlay() -> Style {
    let mut style = Style::new();
    style.position(Position::Absolute { x: 0, y: 0 });
    style.width(Length::Percent(100.0));
    style.height(Length::Percent(100.0));
    style
}

/// The input of an area that grows: in flow, so its lines set the strip's height, between `rows`
/// and `max_rows`.
fn in_flow(rows: u16, max_rows: u16) -> Style {
    let mut style = Style::new();
    style.width(Length::Percent(100.0));
    style.min_height(Length::Cells(rows));
    style.max_height(Length::Cells(max_rows));
    style
}
