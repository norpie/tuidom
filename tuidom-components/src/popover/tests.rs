use tuidom::event::KeyCode;
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn harness(
    open: Signal<bool>,
    trapped: bool,
    clicks: Signal<u32>,
    dismissed: Signal<Vec<PopoverDismiss>>,
) -> Harness {
    Harness::new(20, 6, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box { "test_id": "trigger", focusable: true, text("trigger") },
                box {
                    on_click: move |_| clicks.update(|n| *n += 1),
                    text("outside"),
                },
                if open.get() {
                    Popover {
                        placement: PopoverPlacement::Cell { x: 2, y: 2 },
                        trap_focus: trapped,
                        on_dismiss: move |reason| {
                            dismissed.update(|all| all.push(reason));
                            open.set(false);
                        },
                        box { "test_id": "inside", focusable: true, text("inside") },
                    }
                },
            }
        }
    })
}

#[test]
fn trapped_popover_takes_focus_and_consumes_an_outside_press() {
    let (open, clicks, dismissed) = (state(false), state(0), state(Vec::new()));
    let mut h = harness(open, true, clicks, dismissed);
    let trigger = h.find_attr("test_id", "trigger").unwrap();
    h.focus(trigger);
    open.set(true);
    let _ = h.screen();
    assert_eq!(h.document().focused(), h.find_attr("test_id", "inside"));
    h.click_text("outside");
    assert!(!open.get());
    assert_eq!(clicks.get(), 0);
    assert!(matches!(
        dismissed.get().as_slice(),
        [PopoverDismiss::PressOutside { .. }]
    ));
    assert_eq!(h.document().focused(), Some(trigger));
}

#[test]
fn nontrapping_popover_leaves_focus_and_passes_an_outside_press_through() {
    let (open, clicks, dismissed) = (state(false), state(0), state(Vec::new()));
    let mut h = harness(open, false, clicks, dismissed);
    let trigger = h.find_attr("test_id", "trigger").unwrap();
    h.focus(trigger);
    open.set(true);
    let _ = h.screen();
    assert_eq!(h.document().focused(), Some(trigger));
    h.click_text("inside");
    assert!(open.get());
    h.click_text("outside");
    assert!(!open.get());
    assert_eq!(clicks.get(), 1);
    assert!(matches!(
        dismissed.get().as_slice(),
        [PopoverDismiss::PressOutside { .. }]
    ));

    open.set(true);
    let _ = h.screen();
    h.press(KeyCode::Esc);
    assert!(!open.get());
    assert_eq!(dismissed.get().last(), Some(&PopoverDismiss::Escape));
}

#[test]
fn nontrapping_dismissal_precedes_a_target_that_stops_propagation() {
    let (open, clicks) = (state(true), state(0));
    let mut h = Harness::new(20, 5, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box {
                    on_mouse_down: move |ev| ev.stop_propagation(),
                    on_click: move |_| clicks.update(|n| *n += 1),
                    text("outside"),
                },
                if open.get() {
                    Popover {
                        placement: PopoverPlacement::Cell { x: 2, y: 2 },
                        trap_focus: false,
                        on_dismiss: move |_| open.set(false),
                        text("inside"),
                    }
                },
            }
        }
    });
    h.click_text("outside");
    assert!(!open.get());
    assert_eq!(clicks.get(), 1);
}

#[test]
fn trapped_popover_passes_listed_buttons_through_once_dismissed() {
    let (open, downs) = (state(true), state(Vec::new()));
    let mut h = Harness::new(20, 6, move || {
        install_theme(Theme::dark());
        view! {
            box {
                box {
                    on_mouse_down: move |ev| downs.update(|all| all.push(ev.button)),
                    text("outside"),
                },
                if open.get() {
                    Popover {
                        placement: PopoverPlacement::Cell { x: 2, y: 2 },
                        pass_through: vec![MouseButton::Right],
                        on_dismiss: move |_| open.set(false),
                        box { focusable: true, text("inside") },
                    }
                },
            }
        }
    });
    let (x, y) = h.find_text("outside").unwrap();
    h.click(x, y);
    assert!(!open.get());
    assert!(downs.get().is_empty());

    open.set(true);
    let _ = h.screen();
    h.right_click(x, y);
    assert!(!open.get());
    assert_eq!(downs.get(), vec![MouseButton::Right]);
}
