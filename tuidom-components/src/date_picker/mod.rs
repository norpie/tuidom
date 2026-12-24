#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, EdgeInsets, Style};
use tuidom_ui::{Children, NodeRef, Signal, View, component, derived, state, view};

use crate::autofocus::focus_on_mount;
use crate::calendar::Calendar;
use crate::date::{Date, Weekday};
use crate::field::{FieldLook, FieldText, field_column};
use crate::popover::{Popover, PopoverPlacement};
use crate::theme::use_shape;

/// A field showing `value` as `YYYY-MM-DD`, which opens a [`Calendar`] to pick a day from:
/// `value` is read and written, `None` until a day is picked, with `placeholder` shown until then.
///
/// A click, or Enter or Space while focused, opens the calendar below the field, or above it when
/// that shows more, on the field's day, else on `today`, else on `min`. Picking a day there sets
/// `value` and closes it; Escape or a press outside closes it with `value` unchanged. `today`,
/// `min`, `max` and `week_start` are the calendar's. The field is framed like a
/// [`TextInput`](crate::TextInput), with `label`, `description`, `error` and `disabled` drawn and
/// acting as a [`Select`](crate::Select)'s do.
///
/// `focus_ref` is bound to the field, for the app to focus or read. `autofocus` focuses it once
/// it is mounted, unless disabled then, without opening the calendar.
///
/// `style` is merged over the field's frame.
#[component]
pub fn DatePicker(
    value: Signal<Option<Date>>,
    #[prop(default)] placeholder: String,
    #[prop(default)] today: Option<Date>,
    #[prop(default)] min: Option<Date>,
    #[prop(default)] max: Option<Date>,
    #[prop(default)] week_start: Weekday,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] disabled: bool,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let trigger = focus_ref;
    focus_on_mount(trigger, autofocus, Some(disabled));
    let shape = use_shape();
    let focused = state(false);
    let open = state(false);
    let shown = state(Date::default());

    let look = derived(move || FieldLook {
        disabled: disabled.get(),
        focused: focused.get(),
        invalid: !error.with(String::is_empty),
        shape: shape.get(),
    });
    let frame = derived(move || {
        let mut frame = look.get().frame();
        frame.selectable(false);
        frame.merge(&style.get());
        frame
    });
    let show = move || {
        let start = value
            .get()
            .or(today.get())
            .or(min.get())
            .unwrap_or_default();
        let start = min.get().map_or(start, |min| start.max(min));
        shown.set(max.get().map_or(start, |max| start.min(max)));
        open.set(true);
    };

    let field = Children::new(move || {
        view! {
            box {
                ref: trigger,
                focusable: true,
                disabled: disabled.get(),
                style: frame.get(),
                on_focus: move |_| focused.set(true),
                on_blur: move |_| focused.set(false),
                on_click: move |_| show(),
                on_key_press: move |ev| {
                    if matches!(ev.code, KeyCode::Enter | KeyCode::Char(' ')) {
                        ev.prevent_default();
                        ev.stop_propagation();
                        show();
                    }
                },
                match value.get() {
                    Some(date) => text(date.to_string()) { style: look.get().text() },
                    None => text(placeholder.get()) { style: muted() },
                },
                text(" ▾") { style: muted() },
                if open.get() && trigger.node().is_some() {
                    Popover {
                        placement: trigger.node().map_or_else(PopoverPlacement::default, PopoverPlacement::Below),
                        on_dismiss: move |_| open.set(false),
                        style: surface(),
                        Calendar {
                            selected: shown,
                            on_pick: move |date: Date| {
                                value.set(Some(date));
                                open.set(false);
                            },
                            today: today.get(),
                            min: min.get(),
                            max: max.get(),
                            week_start: week_start.get(),
                        },
                    }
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
        trigger,
        Style::new(),
        field,
    )
}

fn surface() -> Style {
    let mut style = Style::new();
    style.padding(EdgeInsets::symmetric(1, 0));
    style
}

fn muted() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
