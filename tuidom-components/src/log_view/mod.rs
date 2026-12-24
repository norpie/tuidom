#[cfg(test)]
mod tests;

use tuidom::event::KeyCode;
use tuidom::style::{AlignSelf, Color, EdgeInsets, FlexDirection, Length, Overflow, Style};
use tuidom::{Document, NodeId};
use tuidom_ui::{
    Callback, Children, NodeRef, View, component, derived, effect, on_cleanup, on_mount, state,
    text, use_document, view, virtual_list, virtual_list_ref,
};

use crate::autofocus::focus_on_mount;
use crate::inherit::inherited;

/// A scrolling log of `count` lines, each `line` from its index, that keeps the newest line in
/// view as lines are added.
///
/// Only the lines in view exist, so `count` can be large, and `line` runs when a line scrolls into
/// view: a log's lines are not expected to change once written. Each line is one row; a longer
/// one is cut at the right edge. The text can be selected.
///
/// The log follows its end while it is scrolled to the bottom. Scrolling up stops it, and while
/// it is stopped a `↓ N new lines` row at the bottom counts the lines added since; clicking it,
/// pressing End, or scrolling back to the bottom follows again. While the log is focused, Up and
/// Down scroll it a line, PageUp and PageDown a screenful, and Home to the top; at the top or
/// bottom, Up or Down moves focus on as usual.
///
/// `focus_ref` is bound to the log, for the app to focus or read. `autofocus` focuses it once it
/// is mounted.
///
/// `style` is merged over the log's own and must bound its height for it to scroll; see
/// [`virtual_list`](tuidom_ui::virtual_list).
#[component]
pub fn LogView(
    count: usize,
    line: Callback<usize, String>,
    #[prop(default)] focus_ref: NodeRef,
    #[prop(default)] autofocus: bool,
    #[prop(default)] style: Style,
) -> View {
    let frame_ref = focus_ref;
    focus_on_mount(frame_ref, autofocus, None);
    let list = virtual_list_ref();
    let following = state(true);
    let seen = state(0usize);
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.flex_direction(FlexDirection::Column);
        // Without it the frame floors at the full scroll height and outgrows a bounded parent.
        frame.overflow_y(Overflow::Clip);
        frame.merge(&style.get());
        frame
    });

    effect(move || {
        if following.get() {
            seen.set(count.get());
        }
    });
    let unseen = derived(move || {
        if following.get() {
            0
        } else {
            count.get().saturating_sub(seen.get())
        }
    });

    // Scroll events do not bubble, so following is tracked through a listener on the list's own
    // scroll container. It is at the end when its offset reaches the range of the latest layout,
    // the same rule the engine follows the end by.
    on_mount(move || {
        let (Some(doc), Some(body)) = (use_document(), list.node()) else {
            return;
        };
        let at_end = {
            let doc = doc.clone();
            move |y: u16| {
                let end = doc
                    .node(body)
                    .and_then(|node| node.layout)
                    .map_or(0, |layout| layout.max_scroll_y);
                y >= end
            }
        };
        match doc.on_scroll(body, move |ev| following.set(at_end(ev.y))) {
            Ok(handle) => on_cleanup(move || {
                doc.remove_listener(handle);
            }),
            Err(err) => tracing::warn!(?body, "log view cannot track its end: {err}"),
        }
    });

    let scroll = move |code: KeyCode| {
        let taken = frame_ref
            .document()
            .zip(list.node())
            .is_some_and(|(doc, body)| scroll_by_key(&doc, body, code));
        if taken && code == KeyCode::End {
            following.set(true);
        }
        taken
    };

    let lines = Children::new(move || {
        let line = line.clone();
        virtual_list(
            move || count.get(),
            move |i| text(line.call(i)).style(line_style()).into(),
        )
        .style(body_style())
        .overscan(2)
        .list_ref(list)
        .into()
    });

    view! {
        box {
            ref: frame_ref,
            focusable: true,
            style: frame.get(),
            on_key_press: move |ev| {
                if scroll(ev.code) {
                    ev.prevent_default();
                    ev.stop_propagation();
                }
            },
            { lines },
            if unseen.get() > 0 {
                box {
                    style: badge_style(),
                    on_click: move |_| {
                        scroll(KeyCode::End);
                    },
                    text(badge(unseen.get())) { style: inherited() },
                }
            }
        }
    }
}

/// Scroll `body` a line for Up or Down, a screenful for PageUp or PageDown, or to either end for
/// Home or End. Returns whether the key was taken: Up or Down that cannot scroll further is left
/// to focus navigation.
pub(crate) fn scroll_by_key(doc: &Document, body: NodeId, code: KeyCode) -> bool {
    let offset = doc.scroll_offset(body).y;
    let page = doc
        .node(body)
        .and_then(|node| node.layout)
        .map_or(1, |layout| layout.scrollport.height.max(1));
    let y = match code {
        KeyCode::Up => offset.saturating_sub(1),
        KeyCode::Down => offset.saturating_add(1),
        KeyCode::PageUp => offset.saturating_sub(page),
        KeyCode::PageDown => offset.saturating_add(page),
        KeyCode::Home => 0,
        KeyCode::End => u16::MAX,
        _ => return false,
    };
    if let Err(err) = doc.scroll_to(body, 0, y) {
        tracing::warn!(?body, "cannot scroll: {err}");
    }
    doc.scroll_offset(body).y != offset || !matches!(code, KeyCode::Up | KeyCode::Down)
}

fn badge(unseen: usize) -> String {
    if unseen == 1 {
        "↓ 1 new line".to_string()
    } else {
        format!("↓ {unseen} new lines")
    }
}

fn body_style() -> Style {
    let mut style = Style::new();
    style.flex_grow(1.0);
    style.flex_shrink(1.0);
    style.min_height(Length::Cells(0));
    style.overflow_x(Overflow::Clip);
    style.scroll_follow_end(true);
    style
}

fn line_style() -> Style {
    let mut style = Style::new();
    style.height(Length::Cells(1));
    style.flex_shrink(0.0);
    style
}

fn badge_style() -> Style {
    let mut style = Style::new();
    style.align_self(AlignSelf::FlexEnd);
    style.flex_shrink(0.0);
    style.padding(EdgeInsets::new(0, 1, 0, 1));
    style.background(Color::var("--primary"));
    style.color(Color::var("--primary-foreground"));
    style.selectable(false);
    style
}
