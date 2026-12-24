//! The macros in a crate that renames both its dependencies, so that no `::tuidom_ui` or
//! `::tuidom` path resolves.

use dom::event::KeyCode;
use dom::style::Style;
use ui::{Callback, Children, Signal, View, component, state, view};

/// `style!` imported from the engine's own dependency.
mod direct {
    use dom::style;
    use dom::style::Style;

    pub(super) fn column() -> Style {
        style! { flex_direction: column }
    }
}

/// `style!` imported through the re-export.
mod reexported {
    use ui::tuidom::style;
    use ui::tuidom::style::Style;

    pub(super) fn padded(base: Style) -> Style {
        style! { ..base, padding: 0 1 }
    }
}

fn column() -> Style {
    reexported::padded(direct::column())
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
    let double = ui::derived!(total * 2);
    view! {
        box {
            focusable: true,
            on_key_press: move |_| total += step,
            text(format!("total {total} double {double}")),
        }
    }
}

/// The components, with a little of the template around them.
pub fn screen() -> View {
    let name = state(String::from("ann"));
    let picked = state(0);
    view! {
        box {
            style: column(),
            Card {
                title: "card",
                count: 7,
                name: name,
                on_pick: move |n| picked.set(n),
                text("inside"),
            },
            Tally { step: 2 },
            if picked.get() > 0 {
                text(format!("picked {}", picked.get()))
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use ui::testing::Harness;

    use super::*;

    #[test]
    fn the_template_mounts_and_follows_input() {
        let mut h = Harness::new(30, 8, screen);
        let shown = h.screen();
        for text in ["card 7 ann", "inside", "total 0 double 0"] {
            assert!(shown.contains(text), "{text:?} is missing from:\n{shown}");
        }

        h.press(KeyCode::Tab);
        h.press(KeyCode::Char('p'));
        h.press(KeyCode::Tab);
        h.press(KeyCode::Char('x'));
        let shown = h.screen();
        for text in ["picked 7", "total 2 double 4"] {
            assert!(shown.contains(text), "{text:?} is missing from:\n{shown}");
        }
    }
}
