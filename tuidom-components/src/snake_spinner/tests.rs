use std::time::Duration;

use tuidom_ui::testing::Harness;
use tuidom_ui::{state, view};

use super::*;
use crate::test_support::shown;
use crate::theme::{Theme, install_theme};

const STEP: Duration = Duration::from_millis(60);

fn harness(width: u16, view: impl Fn() -> View + Send + Sync + 'static) -> Harness {
    Harness::new(width, 1, move || {
        install_theme(Theme::dark());
        view()
    })
}

fn default_spinner() -> View {
    view! { box { SnakeSpinner {} } }
}

#[test]
fn the_snake_enters_from_the_left_and_leaves_at_the_right() {
    let mut h = harness(12, default_spinner);
    let mut rows = vec![h.row(0)];
    for _ in 0..13 {
        h.advance(STEP);
        rows.push(h.row(0));
    }
    assert_eq!(rows[0], "■⬝⬝⬝⬝⬝⬝⬝");
    assert_eq!(rows[1], "■■⬝⬝⬝⬝⬝⬝");
    assert_eq!(rows[5], "■■■■■■⬝⬝");
    assert_eq!(rows[7], "⬝⬝■■■■■■");
    assert_eq!(rows[12], "⬝⬝⬝⬝⬝⬝⬝■");
    assert_eq!(rows[13], "⬝⬝⬝⬝⬝⬝⬝⬝");
}

#[test]
fn it_pauses_once_at_the_right_then_returns_and_waits_long_at_the_left() {
    let mut h = harness(12, default_spinner);
    h.advance(STEP * 13);
    assert_eq!(h.row(0), "⬝⬝⬝⬝⬝⬝⬝⬝");
    h.advance(STEP);
    assert_eq!(h.row(0), "⬝⬝⬝⬝⬝⬝⬝■");
    h.advance(STEP * 12);
    assert_eq!(h.row(0), "■⬝⬝⬝⬝⬝⬝⬝");
    for _ in 0..20 {
        h.advance(STEP);
        assert_eq!(h.row(0), "⬝⬝⬝⬝⬝⬝⬝⬝");
    }
    h.advance(STEP);
    assert_eq!(h.row(0), "■⬝⬝⬝⬝⬝⬝⬝");
}

#[test]
fn a_different_width_length_pause_and_step_are_honored() {
    let mut h = harness(12, || {
        view! {
            box {
                SnakeSpinner {
                    track_width: 4,
                    snake_len: 2,
                    step: Duration::from_millis(100),
                    right_pause: 2,
                    left_pause: 1,
                }
            }
        }
    });
    let mut rows = vec![h.row(0)];
    for _ in 0..11 {
        h.advance(Duration::from_millis(100));
        rows.push(h.row(0));
    }
    assert_eq!(
        rows,
        [
            "■⬝⬝⬝",
            "■■⬝⬝",
            "⬝■■⬝",
            "⬝⬝■■",
            "⬝⬝⬝■",
            "⬝⬝⬝⬝",
            "⬝⬝⬝⬝",
            "⬝⬝⬝■",
            "⬝⬝■■",
            "⬝■■⬝",
            "■■⬝⬝",
            "■⬝⬝⬝"
        ]
    );
    h.advance(Duration::from_millis(100));
    assert_eq!(h.row(0), "⬝⬝⬝⬝");
    h.advance(Duration::from_millis(100));
    assert_eq!(h.row(0), "■⬝⬝⬝");
}

#[test]
fn the_head_is_primary_and_the_tail_and_track_are_darker() {
    let mut h = harness(12, default_spinner);
    h.advance(STEP * 5);
    let head = h.cell(5, 0).unwrap();
    let tail = h.cell(0, 0).unwrap();
    let track = h.cell(7, 0).unwrap();
    assert_eq!(head.fg, Some(shown(&Theme::dark(), "--primary")));
    assert_ne!(tail.fg, head.fg);
    assert_ne!(track.fg, tail.fg);
}

#[test]
fn a_one_cell_snake_has_no_gradient_to_divide_by() {
    let mut h = harness(12, || {
        view! { box { SnakeSpinner { track_width: 3, snake_len: 1, right_pause: 0, left_pause: 0 } } }
    });
    assert_eq!(h.row(0), "■⬝⬝");
    h.advance(STEP * 2);
    assert_eq!(h.row(0), "⬝⬝■");
    h.advance(STEP);
    assert_eq!(h.row(0), "⬝⬝■");
}

#[test]
fn the_box_holds_one_frames_node() {
    let h = harness(12, default_spinner);
    let doc = h.document();
    let outer = doc.get_children(doc.root())[0];
    let spinner = doc.get_children(outer)[0];
    let children = doc.get_children(spinner);
    assert_eq!(children.len(), 1);
    assert!(matches!(
        doc.get_node(children[0]).unwrap().kind,
        tuidom::NodeKindView::Frames { .. }
    ));
}

#[test]
fn changing_the_width_and_step_after_mount_takes_effect_on_the_same_node() {
    let width = state(4u16);
    let step = state(Duration::from_millis(100));
    let mut h = harness(12, move || {
        view! {
            box {
                SnakeSpinner {
                    track_width: width.get(),
                    snake_len: 2,
                    step: step.get(),
                    right_pause: 0,
                    left_pause: 0,
                }
            }
        }
    });
    let doc = h.document().clone();
    let frames_node = |doc: &tuidom::Document| {
        let outer = doc.get_children(doc.root())[0];
        let spinner = doc.get_children(outer)[0];
        doc.get_children(spinner)[0]
    };
    let node = frames_node(&doc);
    assert_eq!(h.row(0), "■⬝⬝⬝");

    width.set(6);
    step.set(Duration::from_millis(200));
    assert_eq!(frames_node(&doc), node);
    assert_eq!(h.row(0).chars().count(), 6);
    let before = h.row(0);
    h.advance(Duration::from_millis(100));
    assert_eq!(h.row(0), before);
    h.advance(Duration::from_millis(100));
    assert_ne!(h.row(0), before);
}
