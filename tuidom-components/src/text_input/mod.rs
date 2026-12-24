#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, PoisonError};

use tuidom::event::{KeyCode, KeyEvent, KeyModifiers};
use tuidom::style::{
    AlignItems, Color, CursorShape, EdgeInsets, FlexDirection, FlexGap, Length, Overflow, Position,
    Style, TextWrap,
};
use tuidom_ui::{
    Callback, Children, NodeRef, Signal, View, component, derived, effect, state, untracked,
    use_context, view,
};

use crate::autofocus::focus_on_mount;
use crate::field::{FieldLook, FieldText, field_column};
use crate::modal::FormSubmit;
use crate::scrollable::bar_colors;
use crate::text_area::VimMode;
use crate::text_area::vim::{Action, Key, Outcome, Vim};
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
/// `focus_ref` is bound to the input, for the app to focus or read. `autofocus` focuses it once
/// it is mounted, unless disabled then.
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
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    text_field(TextField {
        value,
        focus_ref,
        autofocus,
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
        submit: Submit {
            on_submit: state(on_submit),
            enabled: state(true),
        },
        disabled,
        style,
        vim: None,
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
    pub(crate) submit: Submit,
    pub(crate) disabled: Signal<bool>,
    /// Bound to the input.
    pub(crate) focus_ref: NodeRef,
    pub(crate) autofocus: Signal<bool>,
    pub(crate) style: Signal<Style>,
    /// `None` for a field that has no vim mode.
    pub(crate) vim: Option<VimField>,
}

/// The signals a text area's vim mode is driven by.
#[derive(Clone, Copy)]
pub(crate) struct VimField {
    pub(crate) enabled: Signal<bool>,
    pub(crate) mode: Signal<VimMode>,
}

/// The vim state of one mounted field, and the mode vim last acted in, which tells an app's write
/// to the mode signal from vim's own.
struct VimRuntime {
    vim: Vim,
    mode: VimMode,
}

type SharedVim = Arc<Mutex<VimRuntime>>;

fn lock(vim: &SharedVim) -> std::sync::MutexGuard<'_, VimRuntime> {
    vim.lock().unwrap_or_else(PoisonError::into_inner)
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
        focus_ref: input,
        autofocus,
        style,
        vim,
    } = field;
    focus_on_mount(input, autofocus, Some(disabled));
    let form = use_context::<FormSubmit>();
    let shape = use_shape();
    let focused = state(false);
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
    let vim = vim.map(|field| {
        if untracked(|| field.enabled.get()) {
            field.mode.set(VimMode::Normal);
        }
        let shared = Arc::new(Mutex::new(VimRuntime {
            vim: Vim::default(),
            mode: VimMode::Normal,
        }));
        mode_effect(field, input, value, shared.clone());
        (field, shared)
    });
    let shape_of_cursor = vim.as_ref().map(|(field, _)| *field);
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
        if let Some(field) = shape_of_cursor
            && field.enabled.get()
        {
            style.cursor_shape(match field.mode.get() {
                VimMode::Insert => CursorShape::Bar,
                _ => CursorShape::Block,
            });
        }
        style
    });

    let field = Children::new(move || {
        let vim = vim.clone();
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
                    // Here rather than on the input, so that a listener there, such as that of
                    // `Suggestions`, runs first and can keep a key from the field.
                    on_key_press: move |ev| {
                        if input.node() != Some(ev.target()) {
                            return;
                        }
                        if let Some((field, shared)) = &vim
                            && vim_key(*field, shared, input, value, submit, ev)
                        {
                            return;
                        }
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
                    },
                },
                { footer },
            }
        }
    });
    field_column(text, disabled, input, full_width(), field)
}

/// Runs a key through vim while it is on. Returns whether vim took it; a key it passes carries on to
/// submitting.
fn vim_key(
    field: VimField,
    shared: &SharedVim,
    input: NodeRef,
    value: Signal<String>,
    submit: Submit,
    ev: &mut KeyEvent,
) -> bool {
    if !field.enabled.get() {
        return false;
    }
    let mode = field.mode.get();
    let submits = ev.code == KeyCode::Enter
        && ev.modifiers.is_empty()
        && mode == VimMode::Normal
        && submit.enabled.get();
    if submits {
        return false;
    }
    let (Some(node), Some(doc)) = (input.node(), input.document()) else {
        return false;
    };
    let (Ok(text), Ok(cursor)) = (doc.input_value(node), doc.input_cursor(node)) else {
        return false;
    };
    let key = Key {
        code: ev.code,
        mods: ev.modifiers,
        edits_input: ev.edits_input(),
    };
    let outcome = lock(shared).vim.key(mode, &text, cursor, key);
    match outcome {
        Outcome::Pass => false,
        Outcome::Swallow => {
            ev.prevent_default();
            let chord = ev.modifiers.contains(KeyModifiers::CONTROL)
                || ev.modifiers.contains(KeyModifiers::ALT);
            if !chord {
                ev.stop_propagation();
            }
            true
        }
        Outcome::Act(action) => {
            ev.prevent_default();
            ev.stop_propagation();
            apply(&action, field, shared, input, value);
            true
        }
    }
}

/// Writes what vim decided to the input, the value signal and the mode signal, in that order. No
/// lock is held across a write, since writes run effects.
fn apply(
    action: &Action,
    field: VimField,
    shared: &SharedVim,
    input: NodeRef,
    value: Signal<String>,
) {
    let (Some(node), Some(doc)) = (input.node(), input.document()) else {
        return;
    };
    if let Some(text) = &action.text {
        let _ = doc.set_input_value(node, text.as_str());
        value.set(text.clone());
    }
    let _ = doc.set_input_cursor(node, action.cursor);
    if let Some(range) = &action.selection {
        let _ = doc.set_input_selection(node, range.clone());
    }
    if let Some(copied) = &action.copied {
        doc.copy_to_clipboard(copied.as_str());
    }
    lock(shared).mode = action.mode;
    if field.mode.get() != action.mode {
        field.mode.set(action.mode);
    }
}

/// Brings vim along when the app writes the mode signal itself.
fn mode_effect(field: VimField, input: NodeRef, value: Signal<String>, shared: SharedVim) {
    effect(move || {
        let mode = field.mode.get();
        if !untracked(|| field.enabled.get()) {
            return;
        }
        let acted = lock(&shared).mode;
        if mode == acted {
            return;
        }
        let (Some(node), Some(doc)) = (input.node(), input.document()) else {
            return;
        };
        let (Ok(text), Ok(cursor)) = (doc.input_value(node), doc.input_cursor(node)) else {
            return;
        };
        let action = {
            let mut guard = lock(&shared);
            guard.mode = mode;
            guard.vim.enter(acted, mode, &text, cursor)
        };
        if let Some(action) = action {
            apply(&action, field, &shared, input, value);
        }
    });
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
