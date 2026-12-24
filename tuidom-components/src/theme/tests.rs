use std::sync::{Arc, Mutex};

use tuidom::NodeId;
use tuidom::headless::ScreenColor;
use tuidom::style::{Color, FlexDirection, ResolvedColor, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, View, component, view};

use super::*;
use crate::test_support::literal;

fn filled(var: &str) -> Style {
    let mut style = Style::new();
    style.background(Color::var(var));
    style
}

fn background(h: &Harness, node: NodeId) -> Option<ResolvedColor> {
    h.document().resolved_style(node).unwrap().background
}

#[test]
fn install_declares_the_palette_and_paints_the_root() {
    let h = Harness::new(8, 2, || {
        install_theme(Theme::dark());
        view! { box { text("x") } }
    });
    let doc = h.document();
    let palette = Palette::dark();
    for (name, color) in palette.vars() {
        assert_eq!(doc.color_var(name).as_ref(), Some(color), "{name}");
    }
    assert_eq!(doc.terminal_background(), palette.background);
    assert_eq!(
        background(&h, doc.root()),
        Some(literal(&palette.background))
    );
}

#[test]
fn a_transparent_root_is_unpainted_but_assumes_the_palette_behind_it() {
    let h = Harness::new(8, 2, || {
        install_theme(Theme {
            root: RootBackground::Transparent,
            ..Theme::light()
        });
        view! { box { text("x") } }
    });
    let doc = h.document();
    let root = doc.resolved_style(doc.root()).unwrap();
    assert_eq!(root.background, None);
    assert_eq!(
        root.effective_background,
        literal(&Palette::light().background)
    );
}

#[test]
fn install_keeps_the_rest_of_the_root_style() {
    let h = Harness::new(8, 2, || {
        let doc = tuidom_ui::use_document().unwrap();
        doc.update_style(doc.root(), |s| s.bold(true)).unwrap();
        install_theme(Theme::dark());
        view! { box { text("x") } }
    });
    let doc = h.document();
    assert!(doc.resolved_style(doc.root()).unwrap().bold);
}

#[test]
fn switching_restyles_the_same_nodes_at_once() {
    let slot: Arc<Mutex<Option<Signal<Theme>>>> = Arc::default();
    let handle = Arc::clone(&slot);
    let mut h = Harness::new(8, 2, move || {
        *handle.lock().unwrap() = Some(install_theme(Theme::dark()));
        view! { box { "test_id": "button", style: filled("--primary"), text("ok") } }
    });
    let theme = slot.lock().unwrap().unwrap();
    let before = h.find_attr("test_id", "button").unwrap();
    let dark_cell = h.cell(0, 0).unwrap();

    theme.set(Theme::light());
    let after = h.find_attr("test_id", "button").unwrap();
    assert_eq!(after, before);
    // No time has passed, so this also shows a variable change does not start a transition.
    assert_eq!(
        background(&h, after),
        Some(literal(&Palette::light().primary))
    );
    assert_ne!(h.cell(0, 0).unwrap().bg, dark_cell.bg);
}

#[component]
fn ShowDensity() -> View {
    let shape = use_shape();
    view! { box { text(format!("{:?}", shape.get().density)) } }
}

#[test]
fn a_scope_shadows_the_outer_theme() {
    let mut h = Harness::new(24, 2, || {
        install_theme(Theme::dark());
        let inner = Theme {
            shape: Shape {
                density: Density::Compact,
                ..Shape::default()
            },
            ..Theme::light()
        };
        view! {
            box {
                style: column(),
                box { "test_id": "outer", style: filled("--card"), ShowDensity {} },
                ThemeScope {
                    theme: inner.clone(),
                    box { "test_id": "inner", style: filled("--card"), ShowDensity {} },
                },
            }
        }
    });
    let outer = h.find_attr("test_id", "outer").unwrap();
    let inner = h.find_attr("test_id", "inner").unwrap();
    assert_eq!(background(&h, outer), Some(literal(&Palette::dark().card)));
    assert_eq!(background(&h, inner), Some(literal(&Palette::light().card)));
    assert_eq!(h.row(0).trim_end(), "Comfortable");
    assert_eq!(h.row(1).trim_end(), "Compact");
}

#[test]
fn a_scope_merges_its_style_prop_over_the_declarations() {
    let mut h = Harness::new(8, 2, || {
        install_theme(Theme::dark());
        view! {
            ThemeScope {
                theme: Theme::light(),
                style: filled("--background"),
                box { "test_id": "inside", text("x") },
            }
        }
    });
    let inside = h.find_attr("test_id", "inside").unwrap();
    let scope = h.document().node(inside).unwrap().parent.unwrap();
    assert_eq!(
        background(&h, scope),
        Some(literal(&Palette::light().background))
    );
}

#[test]
fn without_a_theme_the_shape_is_the_default() {
    let mut h = Harness::new(16, 1, || view! { ShowDensity {} });
    assert_eq!(h.row(0).trim_end(), "Comfortable");
}

#[component]
fn ShowPalette() -> View {
    let palette = use_palette();
    view! {
        box {
            text(if palette.get() == Palette::light() { "light" } else { "dark" })
        }
    }
}

#[test]
fn use_palette_follows_the_nearest_theme() {
    let slot: Arc<Mutex<Option<Signal<Theme>>>> = Arc::default();
    let handle = Arc::clone(&slot);
    let mut h = Harness::new(8, 2, move || {
        *handle.lock().unwrap() = Some(install_theme(Theme::dark()));
        view! {
            box {
                style: column(),
                ShowPalette {},
                ThemeScope { theme: Theme::light(), ShowPalette {} },
            }
        }
    });
    assert_eq!(h.row(0).trim_end(), "dark");
    assert_eq!(h.row(1).trim_end(), "light");

    let theme = slot.lock().unwrap().unwrap();
    theme.set(Theme::light());
    assert_eq!(h.row(0).trim_end(), "light");

    let mut h = Harness::new(8, 1, || view! { ShowPalette {} });
    assert_eq!(h.row(0).trim_end(), "dark");
}

fn column() -> Style {
    let mut style = Style::new();
    style.flex_direction(FlexDirection::Column);
    style
}

#[test]
fn plain_text_takes_the_nearest_foreground() {
    let mut h = Harness::new(8, 2, || {
        install_theme(Theme::dark());
        view! {
            box {
                style: column(),
                box { "test_id": "outside", text("a") },
                ThemeScope {
                    theme: Theme::light(),
                    box { "test_id": "inside", text("b") },
                },
            }
        }
    });
    let text_in = |h: &mut Harness, id: &str| {
        let parent = h.find_attr("test_id", id).unwrap();
        let text = h.document().node(parent).unwrap().children[0];
        h.document().resolved_style(text).unwrap().color
    };
    assert_eq!(
        text_in(&mut h, "outside"),
        literal(&Palette::dark().foreground)
    );
    assert_eq!(
        text_in(&mut h, "inside"),
        literal(&Palette::light().foreground)
    );
}

/// The WCAG 2 contrast ratio between two colors as the terminal shows them.
fn contrast_ratio(a: ScreenColor, b: ScreenColor) -> f64 {
    let luminance = |c: ScreenColor| {
        let linear = |channel: u8| {
            let v = f64::from(channel) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The contrast of `text` drawn on `fill` under `theme`, read off the rendered cell.
fn shown_contrast(theme: &Theme, text: &'static str, fill: &'static str) -> f64 {
    let theme = theme.clone();
    let mut h = Harness::new(1, 1, move || {
        install_theme(theme.clone());
        let mut color = Style::new();
        color.color(Color::var(text));
        view! { box { style: filled(fill), text("x") { style: color.clone() } } }
    });
    let cell = h.cell(0, 0).unwrap();
    contrast_ratio(cell.fg.unwrap(), cell.bg.unwrap())
}

#[test]
fn both_palettes_keep_their_text_levels_readable_on_every_surface() {
    for theme in [Theme::dark(), Theme::light()] {
        for fill in ["--background", "--card", "--popover", "--muted", "--accent"] {
            let body = shown_contrast(&theme, "--foreground", fill);
            let muted = shown_contrast(&theme, "--muted-foreground", fill);
            let faint = shown_contrast(&theme, "--faint-foreground", fill);
            assert!(body >= 7.0, "--foreground on {fill}: {body:.2}");
            assert!(muted >= 4.5, "--muted-foreground on {fill}: {muted:.2}");
            assert!(faint >= 2.0, "--faint-foreground on {fill}: {faint:.2}");
            assert!(
                muted < body && faint < muted,
                "text levels out of order on {fill}"
            );
        }
    }
}

#[test]
fn both_palettes_keep_text_on_their_fills_readable() {
    for theme in [Theme::dark(), Theme::light()] {
        for (text, fill) in [
            ("--primary-foreground", "--primary"),
            ("--secondary-foreground", "--secondary"),
            ("--accent-foreground", "--accent"),
            ("--foreground", "--input"),
            ("--primary", "--background"),
            ("--primary", "--card"),
        ] {
            let ratio = shown_contrast(&theme, text, fill);
            assert!(ratio >= 4.5, "{text} on {fill}: {ratio:.2}");
        }
    }
}

#[test]
fn both_palettes_step_each_surface_apart_from_the_one_below() {
    for theme in [Theme::dark(), Theme::light()] {
        for (below, above) in [
            ("--background", "--card"),
            ("--card", "--popover"),
            ("--card", "--accent"),
        ] {
            let step = shown_contrast(&theme, below, above);
            assert!(step > 1.05, "{above} over {below}: {step:.3}");
        }
    }
}

#[test]
fn a_scope_shadows_the_chart_colors() {
    let mut h = Harness::new(8, 2, || {
        install_theme(Theme::dark());
        view! {
            box {
                style: column(),
                box { "test_id": "outer" },
                ThemeScope { theme: Theme::light(), box { "test_id": "inner" } },
            }
        }
    });
    let outer = h.find_attr("test_id", "outer").unwrap();
    let inner = h.find_attr("test_id", "inner").unwrap();
    let chart_1 = |node| {
        h.document()
            .resolve_color(node, &Color::var("--chart-1"))
            .unwrap()
    };
    assert_eq!(chart_1(outer), Some(literal(&Palette::dark().chart_1)));
    assert_eq!(chart_1(inner), Some(literal(&Palette::light().chart_1)));
}

#[test]
fn both_palettes_have_five_distinct_chart_colors() {
    for palette in [Palette::dark(), Palette::light()] {
        let charts = [
            &palette.chart_1,
            &palette.chart_2,
            &palette.chart_3,
            &palette.chart_4,
            &palette.chart_5,
        ];
        for (index, color) in charts.iter().enumerate() {
            assert!(!charts[index + 1..].contains(color));
        }
    }
}

#[test]
fn the_accent_bar_marks_the_left_column_of_every_row() {
    let mut h = Harness::new(8, 3, || {
        install_theme(Theme::dark());
        let mut style = Style::new();
        style.flex_direction(FlexDirection::Column);
        style.border(accent_bar());
        style.border_color(Color::var("--primary"));
        view! { box { style: style.clone(), text("a"), text("b"), text("c") } }
    });
    let primary = crate::test_support::shown(&Theme::dark(), "--primary");
    for (y, ch) in [(0, "a"), (1, "b"), (2, "c")] {
        let bar = h.cell(0, y).unwrap();
        assert_eq!(bar.text, "\u{2503}", "row {y}");
        assert_eq!(bar.fg, Some(primary), "row {y}");
        assert_eq!(h.cell(1, y).unwrap().text, ch, "row {y}");
    }
}
