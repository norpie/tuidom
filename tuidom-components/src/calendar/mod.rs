#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, FlexDirection, FlexGap, JustifyContent, Length, Style};
use tuidom_ui::{Callback, NodeRef, Signal, View, component, derived, state, view};

use crate::autofocus::focus_on_mount;
use crate::date::{Date, Weekday};
use crate::inherit::inherited;
use crate::theme::{FocusMark, use_shape};

/// Cells a day takes, and the gap between days.
const DAY: u16 = 2;
/// Cells the grid takes across: seven days and the six gaps between them.
const WIDTH: u16 = 7 * DAY + 6;

/// A month of days with `selected`, read and written, among them: a header naming the month,
/// a row of weekday names starting on `week_start`, and six weeks of days. The month shown is
/// the selected day's, so moving the selection past the month's edge turns the page.
///
/// While the calendar is focused, Left and Right move the selection a day, Up and Down a week,
/// PageUp and PageDown a month, and Home and End to the first and last day of its week. Enter or
/// Space picks the selected day, calling `on_pick`, as does a click on a day, which also selects
/// it. A click on `‹` or `›` turns the month. With `min` or `max`, the days outside them are
/// muted and the selection stays between them.
///
/// The selected day is filled with `--primary`, and the theme's focus mark is drawn on it while
/// the calendar is focused. Days of the months either side are drawn in `--muted-foreground`,
/// and `today`, when given, in bold. Which day is today is up to the app, since a date has no
/// time zone to work it out from.
///
/// `disabled` blocks focus, picking and turning the month, mutes the title and the days and
/// fills the selected one with `--border`.
///
/// `focus_ref` is bound to the calendar, for the app to focus or read. `autofocus` focuses it
/// once it is mounted, unless disabled then.
///
/// `style` is merged over the calendar's own.
#[component]
pub fn Calendar(
    selected: Signal<Date>,
    #[prop(default)] on_pick: Callback<Date>,
    #[prop(default)] today: Option<Date>,
    #[prop(default)] min: Option<Date>,
    #[prop(default)] max: Option<Date>,
    #[prop(default)] week_start: Weekday,
    #[prop(default)] disabled: bool,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, Some(disabled));
    let shape = use_shape();
    let focused = state(false);
    let on_pick = state(on_pick);
    let clamp = move |date: Date| {
        let date = min.get().map_or(date, |min| date.max(min));
        max.get().map_or(date, |max| date.min(max))
    };
    let allowed = move |date: Date| clamp(date) == date;
    let pick = move |date: Date| {
        if let Some(on_pick) = on_pick.try_get() {
            on_pick.call(date);
        }
    };
    let first_shown = derived(move || {
        let first = selected.get().first_of_month();
        let back =
            (first.weekday().number_from_monday() + 7 - week_start.get().number_from_monday()) % 7;
        first.add_days(-i64::from(back))
    });
    let day_at = move |week: usize, day: usize| first_shown.get().add_days((week * 7 + day) as i64);
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        frame.width(Length::Cells(WIDTH));
        frame.selectable(false);
        frame.merge(&style.get());
        frame
    });
    let day_style = move |date: Date| {
        let mut style = Style::new();
        style.width(Length::Cells(DAY));
        style.flex_shrink(0.0);
        style.justify_content(JustifyContent::FlexEnd);
        if date == selected.get() {
            let mark = (focused.get() && !disabled.get()).then_some(shape.get().focus);
            let (fill, text) = match mark {
                _ if disabled.get() => ("--border", "--muted-foreground"),
                Some(FocusMark::Ring | FocusMark::Bar) => ("--ring", "--background"),
                Some(FocusMark::Reverse) => ("--foreground", "--background"),
                _ => ("--primary", "--primary-foreground"),
            };
            style.background(Color::var(fill));
            style.color(Color::var(text));
            if mark == Some(FocusMark::Underline) {
                style.underline(true);
            }
        } else if !allowed(date) {
            style.color(Color::var("--border"));
        } else if disabled.get() || date.month() != selected.get().month() {
            style.color(Color::var("--muted-foreground"));
        }
        if today.get() == Some(date) {
            style.bold(true);
        }
        style
    };

    view! {
        box {
            ref: focus_ref,
            focusable: true,
            disabled: disabled.get(),
            style: frame.get(),
            on_focus: move |_| focused.set(true),
            on_blur: move |_| focused.set(false),
            on_key_press: move |ev| {
                let current = selected.get();
                let start = week_start.get();
                let into_week = (current.weekday().number_from_monday() + 7
                    - start.number_from_monday())
                    % 7;
                let next = match ev.code {
                    KeyCode::Left => current.add_days(-1),
                    KeyCode::Right => current.add_days(1),
                    KeyCode::Up => current.add_days(-7),
                    KeyCode::Down => current.add_days(7),
                    KeyCode::PageUp => current.add_months(-1),
                    KeyCode::PageDown => current.add_months(1),
                    KeyCode::Home => current.add_days(-i64::from(into_week)),
                    KeyCode::End => current.add_days(i64::from(6 - into_week)),
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        pick(current);
                        current
                    }
                    _ => return,
                };
                ev.prevent_default();
                ev.stop_propagation();
                selected.set(clamp(next));
            },
            box {
                style: header(),
                box {
                    on_click: move || selected.set(clamp(selected.get().add_months(-1))),
                    text(" ‹") { style: arrow() },
                },
                text(format!("{} {}", selected.get().month_name(), selected.get().year())) {
                    style: title(disabled.get())
                },
                box {
                    on_click: move || selected.set(clamp(selected.get().add_months(1))),
                    text("› ") { style: arrow() },
                },
            },
            box {
                style: week(),
                each _, i in 0..7_u8 key = i {
                    text(week_start.get().plus(i).short()) { style: weekday() }
                },
            },
            each _, w in 0..6_usize key = w {
                box {
                    style: week(),
                    each _, d in 0..7_usize key = d {
                        box {
                            style: day_style(day_at(w, d)),
                            on_click: move || {
                                let date = day_at(w, d);
                                if allowed(date) {
                                    selected.set(date);
                                    pick(date);
                                }
                            },
                            text(day_at(w, d).day().to_string()) { style: inherited() },
                        }
                    },
                }
            },
        }
    }
}

fn header() -> Style {
    let mut style = Style::new();
    style.justify_content(JustifyContent::SpaceBetween);
    style
}

fn week() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, 1));
    style
}

fn arrow() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}

fn title(disabled: bool) -> Style {
    let mut style = Style::new();
    style.bold(true);
    if disabled {
        style.color(Color::var("--muted-foreground"));
    }
    style
}

fn weekday() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style.width(Length::Cells(DAY));
    style
}
