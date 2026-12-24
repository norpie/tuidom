#[cfg(test)]
mod tests;
pub(crate) mod vim;

use tuidom::style::{Color, Style};
use tuidom_ui::{Callback, Children, NodeRef, Signal, View, component, effect, state};
pub use vim::VimMode;

use crate::field::FieldText;
use crate::text_input::{Submit, TextField, VimField, text_field};
use crate::theme::{FocusMark, Surface, accent_bar, use_shape};

/// When a [`TextArea`] draws the accent bar down its left edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum BarShown {
    /// While the area has focus: the bar is its focus mark.
    #[default]
    Focused,
    /// Whether it has focus or not, as a prompt that is always where input goes keeps it. Focus
    /// is then shown by the cursor alone.
    Always,
}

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
/// With `submit_on_enter`, plain Enter calls `on_submit`, then the `on_submit` of the
/// [`Modal`](crate::Modal) the area is in, and is not typed; Enter with alt, or shift where the
/// terminal reports it, still breaks a line. Without it the area never submits.
///
/// With `vim`, the area edits like vim: it mounts in normal mode, where keys are commands and
/// printable keys never type, with the usual motions, counts, `d`, `c` and `y` operators, `p`,
/// `r`, `u` and Ctrl-r, and the visual modes. Yanks, deletes and changes also write the system
/// clipboard. `vim_mode` is a two-way signal of the current [`VimMode`]: reading it shows the
/// mode, and writing it switches mode. Escape leaves insert and visual modes without reaching an
/// enclosing [`Modal`](crate::Modal); in normal mode it is left to it. With `submit_on_enter`,
/// Enter in normal mode submits; otherwise it moves to the next line.
///
/// The theme's bar, on a flat field under the [`FocusMark::Bar`] focus mark, shows while the
/// area has focus. `bar: BarShown::Always` keeps it on whether focused or not, unless the area is
/// disabled; under a theme whose fields draw no bar it changes nothing.
///
/// `focus_ref` is bound to the input, for the app to focus or read. `autofocus` focuses it once
/// it is mounted, unless disabled then.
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
    #[prop(default)] submit_on_enter: bool,
    #[prop(default)] vim: bool,
    #[prop(default = state(VimMode::Normal))] vim_mode: Signal<VimMode>,
    #[prop(default)] on_submit: Callback<()>,
    #[prop(default)] bar: BarShown,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let framed = state(Style::new());
    effect(move || {
        let shape = shape.get();
        let draws_bar = shape.field == Surface::Flat && shape.focus == FocusMark::Bar;
        let mut frame = Style::new();
        if bar.get() == BarShown::Always && draws_bar && !disabled.get() {
            frame.border(accent_bar());
            frame.border_color(Color::var("--ring"));
        }
        frame.merge(&style.get());
        framed.set(frame);
    });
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
        submit: Submit {
            on_submit: state(on_submit),
            enabled: submit_on_enter,
        },
        disabled,
        focus_ref,
        autofocus,
        style: framed,
        vim: Some(VimField {
            enabled: vim,
            mode: vim_mode,
        }),
    })
}
