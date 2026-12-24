//! Charts for tuidom: lines, points, bars and sparklines, drawn into canvas buffers.
//!
//! The draw functions need only the engine. Each takes a description and fills a
//! [`CanvasBuffer`](tuidom::canvas::CanvasBuffer), which a canvas node shows:
//!
//! ```
//! use tuidom::Document;
//! use tuidom::canvas::CanvasBuffer;
//! use tuidom::style::Color;
//! use tuidom_charts::{Plot, Series, draw_lines};
//!
//! let points = [(0.0, 3.0), (1.0, 5.0), (2.0, 4.0)];
//! let series = [Series::new(&points, Color::oklch(0.7, 0.15, 250.0))];
//! let mut buffer = CanvasBuffer::new(40, 10);
//! draw_lines(&mut buffer, &Plot { series: &series, ..Plot::default() });
//!
//! let doc = Document::new();
//! let canvas = doc.create_canvas();
//! doc.set_canvas(canvas, buffer)?;
//! doc.append_child(doc.root(), canvas)?;
//! # Ok::<(), tuidom::TuidomError>(())
//! ```
//!
//! The default `components` feature adds `LineChart`, `ScatterChart`, `BarChart` and `Sparkline`,
//! components on `tuidom-ui` that take their colors from a `tuidom-components` theme and redraw when
//! their data or size changes.
//!
//! The [charts guide](https://github.com/norpie/tuidom/blob/main/docs/charts.md) covers both, with
//! scales, ticks and axes.
#![warn(missing_docs)]

// Compiles the programs in the README.
#[cfg(all(doctest, feature = "components"))]
#[doc = include_str!("../README.md")]
struct Readme;

mod axes;
mod bars;
#[cfg(feature = "components")]
mod components;
mod dots;
mod fill;
mod plot;
mod scale;
mod sparkline;

pub use axes::{Area, Axes, Axis, AxisStyle, band};
pub use bars::{Bar, BarOrientation, BarPlot, draw_bars};
#[cfg(feature = "components")]
pub use components::{
    BarChart, ChartBar, ChartSeries, LineChart, ScatterChart, Sparkline, TickLabels,
};
pub use dots::{DotGrid, Marker};
pub use fill::{fill_down, fill_left, fill_right, fill_up};
pub use plot::{Domain, Plot, Series, draw_lines, draw_points};
pub use scale::{LinearScale, Ticks, compact};
pub use sparkline::draw_sparkline;
