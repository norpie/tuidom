#[cfg(test)]
mod tests;

use std::time::Duration;

use tuidom::spans::{Span, SpanStyle};
use tuidom::style::{Color, Style};
use tuidom_ui::{View, boxed, component, dyn_span_frames};

const SNAKE: &str = "■";
const TRACK: &str = "⬝";
/// How much of the base color the tail loses, and the track loses beyond that.
const TAIL_DARKEN: f64 = 0.4;
const TRACK_DARKEN: f64 = 0.5;

/// A snake of `snake_len` cells bouncing along a track of `track_width` cells, with a gradient
/// from a dim tail to a full-color head.
///
/// It enters from the left, leaves at the right, waits `right_pause` steps, comes back the same
/// way and waits `left_pause` steps. One step takes `step`. `color` is the head's color, by
/// default `--primary`; the tail fades toward a darker shade of it and the empty track is darker
/// still. `style` styles the row holding it.
///
/// The whole cycle is one frames node on the engine clock, repainting at the step pace only
/// while the spinner is mounted. A change to any prop sets new frames on that same node, which
/// keeps its phase.
#[component]
pub fn SnakeSpinner(
    #[prop(default = 8)] track_width: u16,
    #[prop(default = 6)] snake_len: u16,
    #[prop(default = Duration::from_millis(60))] step: Duration,
    #[prop(default = 1)] right_pause: u16,
    #[prop(default = 20)] left_pause: u16,
    #[prop(default = Color::var("--primary"))] color: Color,
    #[prop(default)] style: Style,
) -> View {
    // Built without `view!`: a view hole mounts behind a marker node, and the spinner's box
    // holds the frames node alone.
    boxed()
        .dyn_style(move || style.get())
        .child(
            dyn_span_frames(
                move || {
                    cycle(
                        track_width.get(),
                        snake_len.get(),
                        right_pause.get(),
                        left_pause.get(),
                        &color.get(),
                    )
                },
                Duration::from_millis(60),
            )
            .dyn_interval(move || step.get()),
        )
        .into()
}

/// One frame per step of the cycle, the pauses as repeats of the empty-track frame.
fn cycle(
    track_width: u16,
    snake_len: u16,
    right_pause: u16,
    left_pause: u16,
    color: &Color,
) -> Vec<Vec<Span>> {
    (0..step_count(track_width, snake_len, right_pause, left_pause))
        .map(|step| {
            (0..i32::from(track_width))
                .map(
                    |cell| match snake_at(step, cell, track_width, snake_len, right_pause) {
                        Some(t) => Span::new(
                            SNAKE,
                            SpanStyle::default()
                                .color(color.clone().darken(TAIL_DARKEN * (1.0 - f64::from(t)))),
                        ),
                        None => Span::new(
                            TRACK,
                            SpanStyle::default().color(color.clone().darken(TRACK_DARKEN)),
                        ),
                    },
                )
                .collect()
        })
        .collect()
}

/// Steps in one full cycle: a pass each way and both pauses.
fn step_count(track_width: u16, snake_len: u16, right_pause: u16, left_pause: u16) -> usize {
    2 * pass_len(track_width, snake_len) + usize::from(right_pause) + usize::from(left_pause)
}

/// Steps in one pass, from the head entering the track to the tail leaving it.
fn pass_len(track_width: u16, snake_len: u16) -> usize {
    (usize::from(track_width) + usize::from(snake_len)).saturating_sub(1)
}

/// Where `cell` sits in the snake at `step`, from 0.0 at the tail to 1.0 at the head, or `None`
/// when the snake is not on it.
fn snake_at(
    step: usize,
    cell: i32,
    track_width: u16,
    snake_len: u16,
    right_pause: u16,
) -> Option<f32> {
    let pass = pass_len(track_width, snake_len);
    let right_end = pass + usize::from(right_pause);
    let (head, moving_right) = if step < pass {
        (step, true)
    } else if step < right_end {
        return None;
    } else if step < right_end + pass {
        (pass - 1 - (step - right_end), false)
    } else {
        return None;
    };
    let len = i32::from(snake_len);
    let head = head as i32;
    let index = cell - (head - len + 1);
    if !(0..len).contains(&index) {
        return None;
    }
    let along = if len > 1 {
        index as f32 / (len - 1) as f32
    } else {
        1.0
    };
    Some(if moving_right { along } else { 1.0 - along })
}
