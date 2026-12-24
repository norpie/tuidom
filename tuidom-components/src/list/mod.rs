mod reach_end;
#[cfg(test)]
mod tests;

pub(crate) use reach_end::watch_reach_end;

use std::collections::HashSet;

use tuidom::event::MouseButton;
use tuidom::style::{Color, EdgeInsets, FlexDirection, Length, Overflow, Style};
use tuidom_ui::{
    Callback, Children, NodeRef, Signal, View, component, derived, effect, on_mount, state, view,
    virtual_list, virtual_list_ref,
};

use crate::autofocus::focus_on_mount;
use crate::keys::{ListKeys, matches, resolve};
use crate::label::LabelTone;
use crate::marking::{Marking, gutter, gutter_style};
use crate::theme::{RowHighlight, bar_edge, use_shape};

/// A scrolling list of `count` rows, each built by `render` from its index, with one row
/// selected: `selected` is that index, read and written.
///
/// Only the rows in view exist, so `count` can be large. Each row is `row_height` cells tall,
/// one unless given, and `render` runs when a row scrolls into view. While the list is focused,
/// Up and Down move the selection a row, PageUp and PageDown a screenful, and Home and End to
/// either end; at the first or last row, Up or Down moves focus on as usual. However `selected`
/// changes, by these keys or a write from the app, the list scrolls as little as needed to show
/// the selected row, once it has been laid out. Enter calls `on_activate` with the selected
/// index, and a click selects a row, as does a right press, so a surrounding
/// [`ContextMenu`](crate::ContextMenu) acts on the row it opened over. The selected row is filled
/// with `--accent` while the list is focused and `--muted` otherwise; plain text in it takes the
/// matching foreground.
///
/// Given `marked`, rows can also be marked for a bulk action, each marked index drawn with a `✓`
/// in a two-cell column at the start of its row. Space marks or unmarks the selected row, Shift
/// with a key that moves the selection marks every row from where the Shift run started, Ctrl-A
/// marks every row, and Escape clears the marks while there are any. Ctrl+click marks or unmarks
/// a row and Shift+click marks up to it, though many terminals keep Shift+click for their own text
/// selection. A plain click leaves the marks as they are.
///
/// The keys named here are the defaults: `keys`, or a [`ListKeys`] provided by an enclosing
/// scope, binds others.
///
/// `on_reach_end` is called when the view comes within `end_within` rows of the last, none
/// unless given, however it got there: the wheel, the Page keys, or the selection. It is called
/// once per approach, and again only after the view has moved out of that range or `count` has
/// changed, so a list fetched a page at a time can ask for the next one there. A list shorter
/// than its view calls it once laid out, and an empty one never does.
///
/// `focus_ref` is bound to the list, for the app to focus or read. `autofocus` focuses it once
/// it is mounted.
///
/// `style` is merged over the list's own and must bound its height for the list to scroll; see
/// [`virtual_list`](tuidom_ui::virtual_list).
#[component]
pub fn List(
    count: usize,
    render: Callback<usize, View>,
    selected: Signal<usize>,
    #[prop(default)] on_activate: Callback<usize>,
    #[prop(default)] marked: Option<Signal<HashSet<usize>>>,
    #[prop(default = 1)] row_height: u16,
    #[prop(default)] keys: Option<ListKeys>,
    #[prop(default)] on_reach_end: Callback<()>,
    #[prop(default)] end_within: usize,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    focus_on_mount(focus_ref, autofocus, None);
    let keys = resolve(keys);
    let focused = state(false);
    let marking = Marking::new(marked);
    let shape = use_shape();
    let frame_ref = focus_ref;
    let list = virtual_list_ref();
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });

    let select = move |index: usize| {
        selected.set(index);
        list.scroll_into_view(index);
    };
    let page = move || {
        let height = frame_ref
            .layout()
            .map_or(1, |layout| layout.scrollport.height);
        usize::from((height / row_height.get().max(1)).max(1))
    };
    // A row appended with its selection reaches the list after this runs; the ref keeps the
    // index for the list's next count. Created once the list is bound to the ref.
    on_mount(move || {
        effect(move || {
            list.scroll_into_view(selected.get());
        })
    });

    watch_reach_end(
        move || list.node(),
        count,
        move || row_height.get(),
        end_within,
        on_reach_end,
    );

    let rows = Children::new(move || {
        let render = render.clone();
        virtual_list(
            move || count.get(),
            move |i| {
                let content = Children::new({
                    let render = render.clone();
                    move || render.call(i)
                });
                view! {
                    box {
                        style: row_style(selected.get() == i, focused.get(), row_height.get(), LabelTone::Default, shape.get().row),
                        on_click: move |ev| {
                            marking.clicked(selected.get(), i, ev.modifiers, Some);
                            select(i);
                            frame_ref.focus();
                        },
                        on_mouse_down: move |ev| {
                            if ev.button == MouseButton::Right {
                                select(i);
                                frame_ref.focus();
                            }
                        },
                        if marking.enabled() {
                            text(gutter(marking.is_marked(&i))) { style: gutter_style() }
                        },
                        { content }
                    }
                }
            },
        )
        .style(list_style())
        .stride(row_height.get().max(1))
        .overscan(2)
        .list_ref(list)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_focus: move |_| focused.set(true),
            on_blur: move |_| focused.set(false),
            on_key_press: move |ev| {
                let count = count.get();
                if count == 0 {
                    return;
                }
                let keys = keys.get();
                let last = count - 1;
                let current = selected.get().min(last);
                if let Some((step, extend)) = keys.movement(ev.code, ev.modifiers) {
                    let Some(next) = step.apply(current, last, page()) else {
                        return;
                    };
                    marking.moved(current, next, extend, Some);
                    select(next);
                } else if matches(&keys.activate, ev.code, ev.modifiers) {
                    on_activate.call(current);
                } else if !keys.mark_key(ev.code, ev.modifiers).is_some_and(|key| {
                    marking.key(key, Some(current), || (0..count).collect())
                }) {
                    return;
                }
                ev.prevent_default();
                ev.stop_propagation();
            },
            { rows }
        }
    }
}

/// The scroll container fills the list's frame.
pub(crate) fn list_style() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.flex_shrink(1.0);
    style
}

/// A row `height` cells tall. Selected, it is filled and its plain text takes the fill's
/// foreground; otherwise its plain text takes `tone`, so a status cannot make a selection
/// unreadable. Under [`RowHighlight::Bar`] the row has a column at its start for the bar, drawn
/// on the selected row only, and its text stays `--foreground`.
pub(crate) fn row_style(
    selected: bool,
    focused: bool,
    height: u16,
    tone: LabelTone,
    highlight: RowHighlight,
) -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(height.max(1)));
    style.flex_shrink(0.0);
    if !selected && tone != LabelTone::Default {
        style.color_var("--foreground", Color::var(tone.variable()));
    }
    if highlight == RowHighlight::Bar {
        let bar = selected.then(|| {
            Color::var(if focused {
                "--primary"
            } else {
                "--muted-foreground"
            })
        });
        bar_edge(&mut style, EdgeInsets::default(), bar);
        if selected {
            style.background(Color::var(if focused { "--accent" } else { "--muted" }));
        }
    } else if selected {
        let (fill, text) = if focused {
            ("--accent", "--accent-foreground")
        } else {
            ("--muted", "--muted-foreground")
        };
        style.background(Color::var(fill));
        style.color_var("--foreground", Color::var(text));
    }
    style
}
