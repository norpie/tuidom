#[cfg(test)]
mod tests;

use tuidom::NodeId;
use tuidom::style::{Color, EdgeInsets, Style};
use tuidom_ui::{Children, Signal, View, component, derived, node_ref, state, view};

use crate::popover::{PopoverPlacement, placement_position, surface_style};
use crate::theme::{Theme, use_theme};

/// Which side of its content a [`Tooltip`] shows on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TooltipSide {
    /// Above the content, left edges lined up.
    #[default]
    Above,
    /// Below the content, left edges lined up.
    Below,
}

/// `children`, with `text` shown beside them in `--popover` while focus is inside them.
///
/// Hovering focuses, so the tip also shows on hover. It is drawn over everything else and takes
/// no space. `side` is preferred; the tip flips when the opposite side shows more on screen.
///
/// `style` is merged over the tip's own style.
#[component]
pub fn Tooltip(
    text: String,
    #[prop(default)] side: TooltipSide,
    #[prop(default)] style: Style,
    children: Children,
) -> View {
    let theme = use_theme();
    let shown = state(false);
    let content = node_ref();
    let tip = derived(move || {
        let mut tip = tip_style(content.node(), side.get(), theme);
        tip.merge(&style.get());
        tip
    });

    view! {
        box {
            ref: content,
            on_focus: move |_| shown.set(true),
            on_blur: move |_| shown.set(false),
            { children },
            if shown.get() {
                portal {
                    box { style: tip.get(), text(text.get()) { style: tip_text() } }
                }
            },
        }
    }
}

/// The tip's frame, beside the content. The palette is declared on it because the portal mounts
/// it outside any `ThemeScope` the content sits in.
fn tip_style(content: Option<NodeId>, side: TooltipSide, theme: Option<Signal<Theme>>) -> Style {
    let mut style = surface_style(theme);
    style.padding(EdgeInsets::symmetric(1, 0));
    if let Some(content) = content {
        let placement = match side {
            TooltipSide::Above => PopoverPlacement::Above(content),
            TooltipSide::Below => PopoverPlacement::Below(content),
        };
        style.position(placement_position(placement, (0, 0)));
    }
    style
}

fn tip_text() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--popover-foreground"));
    style
}
