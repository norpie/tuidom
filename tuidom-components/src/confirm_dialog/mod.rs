#[cfg(test)]
mod tests;

use tuidom::style::{FlexDirection, FlexGap, JustifyContent, Length, Style, TextWrap};
use tuidom_ui::{Callback, Signal, View, component, derived, state, view};

use crate::button::{Button, ButtonProps, ButtonVariant};
use crate::label::{Label, LabelProps};
use crate::modal::{Modal, ModalProps};

/// A [`Modal`] asking a question while `open` is true: `title`, `message`, and a cancel and a
/// confirm button, reporting the answer to `on_result`.
///
/// Confirming calls `on_result` with `true`. Cancelling, Escape and a press outside call it with
/// `false`. Each closes the dialog. Setting `open` to false from code closes it without a result.
/// Focus starts on the cancel button, so an Enter pressed in passing never confirms.
/// `destructive` draws the confirm button in `--destructive`.
///
/// The message wraps, and the dialog is at most 50 cells wide unless `style` sizes it. `style` is
/// merged over the panel's own style.
#[component]
pub fn ConfirmDialog(
    open: Signal<bool>,
    #[prop(default)] title: String,
    #[prop(default)] message: String,
    #[prop(default = "Confirm".to_string())] confirm_label: String,
    #[prop(default = "Cancel".to_string())] cancel_label: String,
    #[prop(default)] destructive: bool,
    #[prop(default)] on_result: Callback<bool>,
    #[prop(default)] style: Style,
) -> View {
    let on_result = state(on_result);
    let answer = move |confirmed: bool| {
        open.set(false);
        if let Some(on_result) = on_result.try_get() {
            on_result.call(confirmed);
        }
    };
    let panel = derived(move || {
        let mut panel = panel();
        panel.merge(&style.get());
        panel
    });

    view! {
        Modal {
            open: open,
            title: title.get(),
            style: panel.get(),
            on_dismiss: move |_| {
                if let Some(on_result) = on_result.try_get() {
                    on_result.call(false);
                }
            },
            Label { text: message.get(), style: wrapping() },
            box {
                style: buttons(),
                Button {
                    label: cancel_label.get(),
                    variant: ButtonVariant::Outline,
                    on_press: move |_| answer(false),
                },
                Button {
                    label: confirm_label.get(),
                    variant: if destructive.get() {
                        ButtonVariant::Destructive
                    } else {
                        ButtonVariant::Primary
                    },
                    on_press: move |_| answer(true),
                },
            },
        }
    }
}

fn panel() -> Style {
    let mut style = Style::new();
    style.max_width(Length::Cells(50));
    style.gap(FlexGap::new(1, 0));
    style
}

fn wrapping() -> Style {
    let mut style = Style::new();
    style.text_wrap(TextWrap::Wrap);
    style
}

fn buttons() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Row);
    style.justify_content(JustifyContent::FlexEnd);
    style.gap(FlexGap::new(0, 2));
    style
}
