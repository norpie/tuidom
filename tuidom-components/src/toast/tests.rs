use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tuidom::NodeId;
use tuidom::style::{Color, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, View, component, effect, state, view};

use super::*;
use crate::test_support::literal;
use crate::theme::{Palette, Shape, Surface, ThemeScope, install_theme};

/// Hands the toaster it finds to the test.
#[component]
fn Grab(into: Signal<Option<ToasterHandle>>) -> View {
    let toaster = use_toaster();
    into.update(|slot| *slot = toaster);
    view! { box {} }
}

fn harness(clicks: Signal<u32>) -> (Harness, ToasterHandle) {
    harness_with(Theme::dark(), ToastPlacement::default(), clicks)
}

fn harness_in(theme: Theme, clicks: Signal<u32>) -> (Harness, ToasterHandle) {
    harness_with(theme, ToastPlacement::default(), clicks)
}

/// A toaster of 16-cell toasts around a clickable label, on a 30×12 screen, with its handle.
fn harness_with(
    theme: Theme,
    placement: ToastPlacement,
    clicks: Signal<u32>,
) -> (Harness, ToasterHandle) {
    let grabbed = state(None);
    let mut h = Harness::new(30, 12, move || {
        install_theme(theme.clone());
        view! {
            Toaster {
                placement: placement,
                width: 16,
                box {
                    box { on_click: move || clicks.update(|n| *n += 1), text("app") },
                    Grab { into: grabbed },
                }
            }
        }
    });
    h.screen();
    let toaster = grabbed.get().expect("the toaster is in context");
    (h, toaster)
}

fn saved() -> Toast {
    Toast {
        title: "Saved".to_string(),
        description: "All good".to_string(),
        ..Toast::default()
    }
}

fn titled(title: &str) -> Toast {
    Toast {
        title: title.to_string(),
        ..Toast::default()
    }
}

/// The mounted toast cards, oldest first, each inside its slot. The stack also holds the `each`
/// block's empty marker.
fn cards(h: &mut Harness) -> Vec<NodeId> {
    h.screen();
    let doc = h.document();
    let stack = *doc.node(doc.root()).unwrap().children.last().unwrap();
    doc.node(stack)
        .unwrap()
        .children
        .into_iter()
        .filter_map(|slot| doc.node(slot).unwrap().children.first().copied())
        .collect()
}

fn row_of(h: &mut Harness, text: &str) -> Option<i32> {
    h.find_text(text).map(|(_, y)| y)
}

#[test]
fn toasts_tower_from_the_top_right_newest_nearest_the_edge() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(saved());
    toaster.show(titled("Second"));
    h.advance(ENTER);
    assert_eq!(h.row(0), "app");
    assert_eq!(h.row(1), "            ▎              🮇");
    assert_eq!(h.row(2), "            ▎  Second      🮇");
    assert_eq!(h.row(3), "            ▎              🮇");
    assert_eq!(h.row(4), "");
    assert_eq!(h.row(5), "            ▎              🮇");
    assert_eq!(h.row(6), "            ▎  Saved       🮇");
    assert_eq!(h.row(7), "            ▎  All good    🮇");
    assert_eq!(h.row(8), "            ▎              🮇");
}

#[test]
fn a_bottom_placement_towers_upward_from_the_bottom_edge() {
    let (mut h, toaster) = harness_with(Theme::dark(), ToastPlacement::BottomLeft, state(0));
    toaster.show(saved());
    toaster.show(titled("Second"));
    h.advance(ENTER);
    assert_eq!(h.row(3), "  ▎              🮇");
    assert_eq!(h.row(4), "  ▎  Saved       🮇");
    assert_eq!(h.row(5), "  ▎  All good    🮇");
    assert_eq!(h.row(6), "  ▎              🮇");
    assert_eq!(h.row(7), "");
    assert_eq!(h.row(8), "  ▎              🮇");
    assert_eq!(h.row(9), "  ▎  Second      🮇");
    assert_eq!(h.row(10), "  ▎              🮇");
    assert_eq!(h.row(11), "");
}

#[test]
fn a_toast_slides_in_from_the_side_of_the_screen() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("Hello"));
    let card = cards(&mut h)[0];
    assert_eq!(h.document().resolved_style(card).unwrap().opacity, 0.0);

    h.advance(ENTER / 2);
    let partway = h.document().resolved_style(card).unwrap().opacity;
    assert!(partway > 0.0 && partway < 1.0, "{partway}");
    let (x, y) = h.find_text("Hello").unwrap();
    assert!(x > 15 && y == 2, "({x}, {y})");

    h.advance(ENTER / 2);
    assert_eq!(h.document().resolved_style(card).unwrap().opacity, 1.0);
    assert_eq!(h.find_text("Hello"), Some((15, 2)));
}

#[test]
fn a_centered_toast_enters_a_row_past_the_edge() {
    let (mut h, toaster) = harness_with(Theme::dark(), ToastPlacement::TopCenter, state(0));
    toaster.show(titled("Hello"));
    h.advance(ENTER / 10);
    assert_eq!(row_of(&mut h, "Hello"), Some(1));
    h.advance(ENTER - ENTER / 10);
    assert_eq!(h.find_text("Hello"), Some((10, 2)));
}

#[test]
fn a_new_toast_pushes_the_others_along() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("First"));
    h.advance(ENTER);
    assert_eq!(row_of(&mut h, "First"), Some(2));

    toaster.show(titled("Second"));
    h.advance(SHIFT / 2);
    let partway = row_of(&mut h, "First").unwrap();
    assert!(partway > 2 && partway < 6, "{partway}");
    h.advance(SHIFT / 2);
    assert_eq!(row_of(&mut h, "First"), Some(6));
}

#[test]
fn a_toast_still_sliding_in_moves_along_with_the_tower() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("First"));
    h.advance(Duration::from_millis(16));
    toaster.show(titled("Second"));
    h.advance(SHIFT);
    let first = cards(&mut h)[0];
    let rect = h.document().node(first).unwrap().layout.unwrap().rect;
    assert_eq!(rect.y, 5);
    assert!(rect.x > 12, "{}", rect.x);
}

#[test]
fn a_toast_shows_for_its_lifetime_then_slides_out_and_is_removed() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(saved());
    h.advance(LIFETIME);
    let card = cards(&mut h)[0];
    assert_eq!(h.document().resolved_style(card).unwrap().opacity, 1.0);

    h.advance(EXIT / 2);
    let partway = h.document().resolved_style(card).unwrap().opacity;
    assert!(partway > 0.0 && partway < 1.0, "{partway}");
    assert!(h.find_text("Saved").is_none_or(|(x, y)| x > 15 && y == 2));

    h.advance(EXIT / 2);
    assert!(cards(&mut h).is_empty());
    assert!(h.find_text("Saved").is_none());
}

#[test]
fn a_click_dismisses_a_toast_and_the_app_stays_clickable() {
    let clicks = state(0);
    let (mut h, toaster) = harness(clicks);
    toaster.show(saved());
    h.advance(ENTER);
    h.click_text("app");
    assert_eq!(clicks.get(), 1);
    assert_eq!(cards(&mut h).len(), 1);

    h.click_text("Saved");
    h.advance(EXIT);
    assert!(cards(&mut h).is_empty());
    assert_eq!(clicks.get(), 1);
}

#[test]
fn the_tower_closes_the_gap_a_leaving_toast_leaves() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("First"));
    toaster.show(titled("Second"));
    h.advance(ENTER);
    h.click_text("Second");
    h.advance(ENTER);
    assert_eq!(row_of(&mut h, "First"), Some(2));
    assert!(h.find_text("Second").is_none());
}

#[test]
fn only_the_three_nearest_the_edge_show() {
    let (mut h, toaster) = harness(state(0));
    for title in ["One", "Two", "Three", "Four"] {
        toaster.show(titled(title));
    }
    h.advance(ENTER);
    assert!(h.find_text("One").is_none());
    assert!(h.find_text("Four").is_some());

    h.click_text("Four");
    h.advance(ENTER);
    assert!(h.find_text("One").is_some());
}

#[test]
fn dismissing_one_toast_leaves_the_others_on_their_own_clocks() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(saved());
    h.advance(Duration::from_secs(2));
    toaster.show(titled("Second"));
    h.advance(LIFETIME - Duration::from_secs(2));
    h.advance(EXIT);
    assert!(h.find_text("Saved").is_none());
    assert!(h.find_text("Second").is_some());
    h.advance(Duration::from_secs(2) - EXIT);
    h.advance(EXIT);
    assert!(cards(&mut h).is_empty());
}

#[test]
fn the_tone_colors_the_side_bars_on_every_surface() {
    let dark = Palette::dark();
    for surface in [Surface::Bordered, Surface::HalfBlock, Surface::Flat] {
        let theme = Theme {
            shape: Shape {
                container: surface,
                ..Shape::default()
            },
            ..Theme::dark()
        };
        let (mut h, toaster) = harness_in(theme, state(0));
        toaster.show(Toast {
            title: "Failed".to_string(),
            tone: Tone::Destructive,
            ..Toast::default()
        });
        let card = cards(&mut h)[0];
        let style = h.document().resolved_style(card).unwrap();
        assert_eq!(style.border.sides, Sides::new(false, true, false, true));
        assert_eq!(
            style.border_color,
            Some(literal(&dark.destructive)),
            "{surface:?}"
        );
        assert_eq!(
            style.background,
            Some(literal(&dark.popover)),
            "{surface:?}"
        );
    }
}

#[test]
fn toasts_take_the_theme_the_toaster_is_in() {
    let mut palette = Palette::light();
    palette.popover = Color::red();
    let scoped = Theme {
        palette,
        ..Theme::light()
    };
    let grabbed = state(None);
    let mut h = Harness::new(30, 10, move || {
        install_theme(Theme::dark());
        view! {
            box {
                ThemeScope {
                    theme: scoped.clone(),
                    Toaster { Grab { into: grabbed } },
                },
            }
        }
    });
    h.screen();
    grabbed.get().unwrap().show(saved());
    let card = cards(&mut h)[0];
    assert_eq!(
        h.document().resolved_style(card).unwrap().background,
        Some(ResolvedColor::red())
    );
}

#[test]
fn there_is_no_toaster_outside_one() {
    let grabbed = state(None);
    let mut h = Harness::new(4, 1, move || view! { Grab { into: grabbed } });
    h.screen();
    assert!(grabbed.get().is_none());
}

#[test]
fn the_style_prop_merges_over_the_stack() {
    let grabbed = state(None);
    let mut h = Harness::new(30, 12, move || {
        install_theme(Theme::dark());
        let mut dimmed = Style::new();
        dimmed.opacity(0.5);
        view! { Toaster { style: dimmed.clone(), Grab { into: grabbed } } }
    });
    h.screen();
    grabbed.get().unwrap().show(titled("Second"));
    let card = cards(&mut h)[0];
    let slot = h.document().node(card).unwrap().parent.unwrap();
    let stack = h.document().node(slot).unwrap().parent.unwrap();
    assert_eq!(h.document().resolved_style(stack).unwrap().opacity, 0.5);
}

static ERROR_RUNS: AtomicUsize = AtomicUsize::new(0);

/// Toasts `error` from an effect.
#[component]
fn ShowErrors(error: Signal<&'static str>) -> View {
    let toaster = use_toaster();
    effect(move || {
        let title = error.get();
        // Stops an effect that reruns itself from running up to the flush limit.
        if ERROR_RUNS.fetch_add(1, Ordering::SeqCst) >= 10 {
            return;
        }
        if let Some(toaster) = toaster {
            toaster.show(titled(title));
        }
    });
    view! { box {} }
}

#[test]
fn an_effect_that_shows_a_toast_runs_only_for_what_it_reads() {
    let error = state("first");
    let mut h = Harness::new(30, 12, move || {
        install_theme(Theme::dark());
        view! { Toaster { ShowErrors { error: error } } }
    });
    assert_eq!(ERROR_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(cards(&mut h).len(), 1);

    error.set("second");
    // A write from here runs its effects when the screen next settles, which `cards` waits for.
    assert_eq!(cards(&mut h).len(), 2);
    assert_eq!(ERROR_RUNS.load(Ordering::SeqCst), 2);

    error.set("third");
    assert_eq!(cards(&mut h).len(), 3);
    assert_eq!(ERROR_RUNS.load(Ordering::SeqCst), 3);
}

#[test]
fn an_update_changes_a_toast_in_place_and_moves_the_tower() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("First"));
    let second = toaster.show(titled("Second"));
    h.advance(ENTER);
    assert_eq!(row_of(&mut h, "First"), Some(6));
    let before = cards(&mut h);

    toaster.update(second, titled("Done").description("All good"));
    h.screen();
    h.advance(SHIFT);
    assert_eq!(cards(&mut h), before);
    assert!(h.find_text("Second").is_none());
    assert_eq!(row_of(&mut h, "Done"), Some(2));
    assert_eq!(row_of(&mut h, "All good"), Some(3));
    assert_eq!(row_of(&mut h, "First"), Some(7));
}

#[test]
fn an_update_starts_the_time_again_even_with_the_same_toast() {
    let (mut h, toaster) = harness(state(0));
    let id = toaster.show(saved());
    let second = Duration::from_secs(1);
    h.advance(LIFETIME - second);

    toaster.update(id, saved());
    h.screen();
    h.advance(LIFETIME - second);
    let card = cards(&mut h)[0];
    h.advance(EXIT);
    assert_eq!(h.document().resolved_style(card).unwrap().opacity, 1.0);

    h.advance(second - EXIT);
    h.advance(EXIT);
    assert!(cards(&mut h).is_empty());
}

#[test]
fn a_persistent_toast_stays_until_clicked_or_dismissed() {
    let (mut h, toaster) = harness(state(0));
    toaster.show(titled("Clicked").persistent());
    let dismissed = toaster.show(titled("Dismissed").persistent());
    h.advance(LIFETIME * 3);
    h.advance(EXIT);
    assert_eq!(cards(&mut h).len(), 2);

    h.click_text("Clicked");
    h.advance(EXIT);
    assert_eq!(cards(&mut h).len(), 1);

    toaster.dismiss(dismissed);
    h.screen();
    h.advance(EXIT / 2);
    let card = cards(&mut h)[0];
    let partway = h.document().resolved_style(card).unwrap().opacity;
    assert!(partway > 0.0 && partway < 1.0, "{partway}");
    h.advance(EXIT / 2);
    assert!(cards(&mut h).is_empty());
}

#[test]
fn an_update_can_give_a_persistent_toast_a_time() {
    let (mut h, toaster) = harness(state(0));
    let id = toaster.show(titled("Uploading").persistent());
    h.advance(LIFETIME);

    toaster.update(id, titled("Uploaded").duration(Duration::from_secs(1)));
    h.screen();
    h.advance(Duration::from_millis(999));
    assert!(h.find_text("Uploaded").is_some());
    h.advance(Duration::from_millis(1));
    h.advance(EXIT);
    assert!(cards(&mut h).is_empty());
}

#[test]
fn a_toast_dismissed_as_it_is_shown_never_shows() {
    let (mut h, toaster) = harness(state(0));
    let id = toaster.show(saved());
    toaster.dismiss(id);
    assert!(cards(&mut h).is_empty());
    assert!(h.find_text("Saved").is_none());
}

#[test]
fn calls_for_a_leaving_gone_or_foreign_toast_change_nothing() {
    let (_other, elsewhere) = harness(state(0));
    let foreign = elsewhere.show(saved());

    let (mut h, toaster) = harness(state(0));
    let id = toaster.show(titled("Kept"));
    h.advance(ENTER);
    toaster.dismiss(foreign);
    toaster.update(foreign, titled("Foreign"));
    assert!(h.find_text("Kept").is_some());
    assert!(h.find_text("Foreign").is_none());

    toaster.dismiss(id);
    h.screen();
    h.advance(EXIT / 2);
    let card = cards(&mut h)[0];
    let partway = h.document().resolved_style(card).unwrap().opacity;
    toaster.dismiss(id);
    toaster.update(id, titled("Late"));
    h.screen();
    assert_eq!(
        h.document().resolved_style(card).unwrap().opacity,
        partway,
        "the slide started over"
    );
    assert!(h.find_text("Late").is_none());
    h.advance(EXIT / 2);
    assert!(cards(&mut h).is_empty());

    toaster.dismiss(id);
    toaster.update(id, titled("Gone"));
    assert!(cards(&mut h).is_empty());
}

#[test]
fn an_effect_that_dismisses_and_updates_toasts_is_not_rerun_by_them() {
    let (mut h, toaster) = harness(state(0));
    let updated = toaster.show(titled("First"));
    let dismissed = toaster.show(titled("Second"));
    h.screen();

    let runs = state(0);
    effect(move || {
        // Stops an effect that reruns itself from running up to the flush limit.
        if untracked(|| runs.get()) < 10 {
            runs.update(|runs| *runs += 1);
            toaster.update(updated, titled("Changed"));
            toaster.dismiss(dismissed);
        }
    });
    h.advance(ENTER);
    assert_eq!(runs.get(), 1);
    assert!(h.find_text("Changed").is_some());
}
