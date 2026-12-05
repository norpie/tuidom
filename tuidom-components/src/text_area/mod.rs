#[cfg(test)]
mod tests;

use tuidom::style::Style;
use tuidom_ui::{Children, Signal, View, component, state};

use crate::field::FieldText;
use crate::text_input::{TextField, text_field};

/// A multiline text field bound to `value`, `rows` tall, framed like a
/// [`TextInput`](crate::TextInput) and taking its `label`, `description`, `error`, `placeholder`
/// and `disabled` the same way.
///
/// Enter inserts a line break, and Up and Down move between lines, staying put on the first and
/// last instead of moving focus, so Tab and Shift-Tab are how the keyboard leaves it. Lines wrap
/// at the area's width, and the content scrolls to keep the cursor in view and with the wheel,
/// with a bar in its last column, kept free for it, once there are more lines than rows. With
/// `wrap: false` lines run on, and the content also scrolls sideways to follow the cursor. Stretched taller by its container, it shows
/// more rows, its text kept at the top. It fills its container's width unless `style` sets one.
///
/// A `max_rows` above `rows` makes the area start `rows` tall and grow with its lines, wrapped
/// ones counted, up to `max_rows`, and scroll from there; otherwise it stays `rows` tall. `footer`
/// is drawn inside the frame under the text, after a blank row at comfortable density, so it
/// shares the fill and, under the bar focus mark, the bar: a prompt's status line goes there.
///
/// `style` is merged over the field's frame.
#[component]
pub fn TextArea(
    value: Signal<String>,
    #[prop(default = 3)] rows: u16,
    #[prop(default)] max_rows: u16,
    #[prop(default = true)] wrap: bool,
    #[prop(default)] label: String,
    #[prop(default)] description: String,
    #[prop(default)] error: String,
    #[prop(default)] placeholder: String,
    #[prop(default)] disabled: bool,
    #[prop(default)] footer: Children,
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
        mask: state(None),
        rows: Some(rows),
        max_rows,
        footer,
        wrap,
        disabled,
        style,
    })
}
