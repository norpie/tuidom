#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{Color, Style};
use tuidom_ui::{Children, NodeRef, Signal, View, component, derived, state, view};

use crate::autofocus::focus_on_mount;
use crate::field::{FieldLook, FieldText, field_column};
use crate::popover::PopoverPlacement;
use crate::popup_list::{Choice, PopupList, choice, option_rows};
use crate::theme::use_shape;

/// A field showing the selected option, which opens a list of `options` to pick from: `selected`
/// is the index into `options`, read and written, and `None` while nothing is chosen. The field
/// then shows `placeholder` in `--muted-foreground`, as it does for an index past the end, and
/// the list opens on its first option.
///
/// A click, or Enter or Space while focused, opens the list beside the field, drawn over
/// everything else in `--popover`. While it is open it holds the keyboard: Up and Down, or
/// hovering, move a highlight in `--accent`, Enter or Space picks the highlighted option and closes it, and Escape
/// or a press anywhere outside closes it without changing the selection. Below is preferred, but
/// the list flips above when that shows more. Past eight options it scrolls, keeping the
/// highlight in view. The field is framed like
/// a [`TextInput`](crate::TextInput) and is as wide as the widest option or `placeholder`, and
/// so is the list, so a field stretched wider than that is wider than its list. `label`, when set, is drawn in
/// bold above the field, and a click on it focuses the field. `description` and `error` are drawn
/// below it as a [`TextInput`](crate::TextInput)'s are. `disabled` keeps it closed and mutes it
/// and its label.
///
/// `focus_ref` is bound to the field, for the app to focus or read. `autofocus` focuses it once
/// it is mounted, unless disabled then, without opening the list.
///
/// `style` is merged over the field's frame.
#[component]
pub fn Select(
    options: Vec<String>,
    selected: Signal<Option<usize>>,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] placeholder: String,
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
    let Choice {
        chosen,
        text: shown,
        style: text_style,
    } = choice(options, selected, placeholder, look);

    let show = move || {
        if !options.get().is_empty() {
            open.set(true);
        }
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
                text(shown.get()) { style: text_style.get() },
                text(" ▾") { style: chevron() },
                if open.get() {
                    PopupList {
                        rows: option_rows(&options.get(), chosen.get()),
                        placement: trigger.node().map(PopoverPlacement::Below),
                        initial: chosen.get().unwrap_or(0),
                        max_rows: Some(MAX_ROWS),
                        on_choose: move |index| {
                            selected.set(Some(index));
                            open.set(false);
                        },
                        on_close: move |_| open.set(false),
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

/// The most options the open list shows at once before it scrolls.
const MAX_ROWS: u16 = 8;

fn chevron() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
