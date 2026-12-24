//! The macros in a crate whose one dependency is `tuidom-ui`, with the engine reached through
//! its re-export. The templates and styles cover the paths the macros emit.

use std::time::Duration;

use tuidom_ui::tuidom::event::KeyCode;
use tuidom_ui::tuidom::spans::{Span, SpanStyle};
use tuidom_ui::tuidom::style;
use tuidom_ui::tuidom::style::Style;
use tuidom_ui::{Callback, Children, Signal, View, component, state, view};

// Compiles the example in `tuidom-ui-macros`' README, which that crate cannot do itself.
#[cfg(doctest)]
#[doc = include_str!("../../../../../tuidom-ui-macros/README.md")]
struct MacrosReadme;

fn column() -> Style {
    style! { flex_direction: column }
}

fn overlay() -> Style {
    style! { position: absolute(12, 0) }
}

/// A style taking every engine path `style!` emits.
pub fn decorated() -> Style {
    style! {
        ..column(),
        --accent: oklch(0.6, 0.2, 250),
        color: --accent.darken(0.1),
        background: black,
        width: 100%,
        height: 1,
        min_width: auto,
        padding: 0 1,
        gap: 0 1,
        border: rounded left right,
        half_block_edges: top,
        scrollbar_charset: block,
        opacity: inherit,
        position: flow,
    }
}

#[component]
fn Card(
    title: String,
    #[prop(default = 1)] count: i32,
    on_pick: Option<Callback<i32>>,
    name: Signal<String>,
    children: Children,
) -> View {
    view! {
        box {
            style: column(),
            focusable: true,
            on_key_press: move |ev| {
                if ev.code == KeyCode::Char('p')
                    && let Some(pick) = &on_pick
                {
                    pick.call(count.get());
                }
            },
            text(format!("{} {} {}", title.get(), count.get(), name.get())),
            { children }
        }
    }
}

#[component(reactive)]
fn Tally(step: i32) -> View {
    let total = state(0);
    let double = tuidom_ui::derived!(total * 2);
    view! {
        box {
            focusable: true,
            on_key_press: move |_| total += step,
            text(format!("total {total} double {double}")),
        }
    }
}

/// One of each thing a template can hold.
pub fn screen() -> View {
    let name = state(String::from("ann"));
    let picked = state(0);
    let grown = state(false);
    let items = state(vec![10, 20]);
    let dots = state(vec![String::from("dots")]);
    view! {
        box {
            style: column(),
            focusable: true,
            on_key_press: move |ev| {
                if ev.code == KeyCode::Char('g') {
                    grown.set(true);
                    items.update(|items| items.push(30));
                }
            },
            Card {
                title: "card",
                count: 7,
                name: name,
                on_pick: move |n| picked.set(n),
                text("inside"),
            },
            Tally { step: 2 },
            text(vec![
                Span::plain("picked "),
                Span::new(picked.get().to_string(), SpanStyle::default().bold()),
            ]),
            if grown.get() {
                text("grown")
            } else {
                text("small")
            },
            match items.get().len() {
                0 => {}
                n if n > 2 => { text(format!("many {n}")) }
                n => text(format!("few {n}")),
            },
            each i, item in items.get() key = item {
                text(format!("{i}:{item}"))
            },
            frames(["spin"], Duration::from_secs(1)),
            frames(dots.get(), Duration::from_secs(1)),
            box { style: decorated() },
            portal {
                box { style: overlay(), text("portal") }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use tuidom_ui::testing::Harness;

    use super::*;

    #[test]
    fn the_template_mounts_and_follows_input() {
        let mut h = Harness::new(30, 16, screen);
        let shown = h.screen();
        for text in [
            "card 7 ann",
            "inside",
            "total 0 double 0",
            "picked 0",
            "small",
            "few 2",
            "0:10",
            "1:20",
            "spin",
            "dots",
            "portal",
        ] {
            assert!(shown.contains(text), "{text:?} is missing from:\n{shown}");
        }

        h.press(KeyCode::Tab);
        h.press(KeyCode::Tab);
        h.press(KeyCode::Char('p'));
        h.press(KeyCode::Char('g'));
        h.press(KeyCode::Tab);
        h.press(KeyCode::Char('x'));
        let shown = h.screen();
        for text in ["picked 7", "grown", "many 3", "2:30", "total 2 double 4"] {
            assert!(shown.contains(text), "{text:?} is missing from:\n{shown}");
        }
    }
}
