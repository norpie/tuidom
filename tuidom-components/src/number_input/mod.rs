#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::{
    Callback, Children, NodeRef, Signal, View, component, effect, state, untracked, view,
};

use crate::field::FieldText;
use crate::text_input::{Submit, TextField, text_field};

/// A text field bound to a number: `value`, read and written, kept between `min` and `max`.
///
/// While the field is focused, Up and Down add or take `step`. Typed text is read when Enter is
/// pressed or the field loses focus: a number outside the range is clamped into it, and text
/// that is not a number is replaced by the last value. The value is shown with as many decimals
/// as `step` has, so stepping by 0.1 shows `0.3` rather than the float sum's long tail. Writing
/// `value` from outside updates the text.
///
/// Enter reads the text, calls `on_submit`, then the `on_submit` of the
/// [`Modal`](crate::Modal) the field is in, if any.
///
/// `label`, `description`, `error`, `disabled`, `focus_ref`, `autofocus` and `style` are a
/// [`TextInput`](crate::TextInput)'s.
#[component]
pub fn NumberInput(
    value: Signal<f64>,
    #[prop(default = 1.0)] step: f64,
    #[prop(default = f64::NEG_INFINITY)] min: f64,
    #[prop(default = f64::INFINITY)] max: f64,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] disabled: bool,
    #[prop(default)] on_submit: Callback<()>,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let shown = move |number: f64| format_with(number, step.get());
    let text = state(untracked(|| shown(value.get())));
    effect(move || {
        let number = value.get();
        text.set(untracked(|| shown(number)));
    });
    let clamp = move |number: f64| {
        let (min, max) = (min.get(), max.get());
        if min <= max {
            number.clamp(min, max)
        } else {
            number
        }
    };
    let set = move |number: f64| {
        let number = clamp(number);
        value.set(number);
        text.set(shown(number));
    };
    let commit = move || {
        let parsed = text.with(|text| text.trim().parse::<f64>().ok());
        set(parsed
            .filter(|number| number.is_finite())
            .unwrap_or(value.get()));
    };

    let on_submit = state(on_submit);
    // The number is read first, so the handler and the modal's after it find it in `value`.
    let submit = state(Callback::new(move |()| {
        commit();
        on_submit.get().call(());
    }));

    let field = Children::new(move || {
        text_field(TextField {
            value: text,
            text: FieldText {
                label,
                description,
                error,
            },
            placeholder: state(String::new()),
            mask: state(None),
            rows: None,
            max_rows: state(0),
            footer: Children::default(),
            wrap: state(false),
            submit: Submit {
                on_submit: submit,
                enabled: state(true),
            },
            disabled,
            focus_ref,
            autofocus,
            style,
            vim: None,
        })
    });

    view! {
        box {
            style: column(),
            on_key_press: move |ev| {
                if disabled.get() || !ev.modifiers.is_empty() {
                    return;
                }
                match ev.code {
                    KeyCode::Up | KeyCode::Down => {
                        commit();
                        let delta = if ev.code == KeyCode::Up { step.get() } else { -step.get() };
                        set(value.get() + delta);
                    }
                    _ => return,
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            on_blur: move |_| commit(),
            { field },
        }
    }
}

/// `number` with as many decimals as `step` shows.
fn format_with(number: f64, step: f64) -> String {
    let step = step.to_string();
    let decimals = step
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    format!("{number:.decimals$}")
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style.width(Length::Percent(100.0));
    style
}
