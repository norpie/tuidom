use tuidom::canvas::CanvasBuffer;
use tuidom::style::{Color, Style};
use tuidom_ui::{Children, Derived, View, component, derived, state, view};

use super::{ChartBar, TickLabels, axis_style, canvas_style, chart_color, frame};
use crate::bars::{Bar, BarOrientation, BarPlot, draw_bars};
use crate::plot::Domain;

/// Labelled values drawn as bars from zero, along a value axis.
///
/// It fills its container unless `style` sizes it, and `style` is merged over its own. A
/// `title` is shown bold above the chart. Bars take `--chart-1` unless they set a color, and
/// the axes `--muted-foreground`. The chart redraws when its props or its size change.
#[component]
pub fn BarChart(
    bars: Vec<ChartBar>,
    #[prop(default)] orientation: BarOrientation,
    #[prop(default)] domain: Domain,
    #[prop(default)] labels: TickLabels,
    #[prop(default)] title: String,
    #[prop(default)] style: Style,
) -> View {
    let size = state((0u16, 0u16));
    let body = Children::new(move || {
        view! {
            canvas {
                style: canvas_style(),
                on_size_change: move |ev| size.set((ev.width, ev.height)),
                buffer: {
                    let (width, height) = size.get();
                    let mut buffer = CanvasBuffer::new(width, height);
                    let all = bars.get();
                    let drawn: Vec<Bar> = all
                        .iter()
                        .map(|bar| {
                            let color = bar.color.clone().unwrap_or_else(|| chart_color(0));
                            Bar::new(&bar.label, bar.value, color)
                        })
                        .collect();
                    let labels = labels.get();
                    let plot = BarPlot {
                        bars: &drawn,
                        orientation: orientation.get(),
                        domain: domain.get(),
                        format: labels.format(),
                        axes: Some(axis_style()),
                    };
                    draw_bars(&mut buffer, &plot);
                    buffer
                },
            }
        }
    });
    let no_legend: Derived<Vec<(String, Color)>> = derived(Vec::new);
    frame(title, style, no_legend, body)
}
