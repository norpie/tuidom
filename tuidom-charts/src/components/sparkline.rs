use tuidom::canvas::CanvasBuffer;
use tuidom::style::{Color, Length, Style};
use tuidom_ui::{View, component, derived, state, view};

use crate::plot::Domain;
use crate::sparkline::draw_sparkline;

/// Values drawn as a column of blocks each, with no axes, the newest at the right once they
/// fill its width.
///
/// It fills its container's width and one row unless `style` sizes it, and `style` is merged
/// over its own. It is drawn in `color`, `--chart-1` unless set, and redraws when its props or
/// its size change.
#[component]
pub fn Sparkline(
    values: Vec<f64>,
    #[prop(default)] domain: Domain,
    #[prop(default = Color::var("--chart-1"))] color: Color,
    #[prop(default)] style: Style,
) -> View {
    let size = state((0u16, 0u16));
    let sized = derived(move || {
        let mut sized = Style::new();
        sized.width(Length::Percent(100.0));
        sized.height(Length::Cells(1));
        sized.merge(&style.get());
        sized
    });
    view! {
        canvas {
            style: sized.get(),
            on_size_change: move |ev| size.set((ev.width, ev.height)),
            buffer: {
                let (width, height) = size.get();
                let mut buffer = CanvasBuffer::new(width, height);
                draw_sparkline(&mut buffer, &values.get(), domain.get(), color.get());
                buffer
            },
        }
    }
}
