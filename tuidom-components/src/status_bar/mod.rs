#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tuidom::style::{
    AlignItems, Color, Display, EdgeInsets, FlexGap, JustifyContent, Length, Overflow, Style,
};
use tuidom_ui::{
    Children, Derived, NodeRef, Signal, View, component, derived, effect, node_ref, on_cleanup,
    provide_context, state, untracked, use_context, view,
};
use unicode_width::UnicodeWidthStr;

use crate::theme::{Density, use_shape};

/// Columns between the items of a side, and between the two sides.
const GAP: u16 = 2;

/// A bar across its container, with `left` at its start and `right` at its end.
///
/// It has no fill of its own and sits on whatever is behind it, as a footer of hints does on the
/// app's background; a `background` in `style` gives it one.
///
/// Plain text inside keeps the surrounding `--foreground`. Each side lays its content out in a
/// row, so several items passed as a [`fragment`](tuidom_ui::fragment) sit two cells apart, and
/// the two sides keep at least two cells between them. The bar does not pin itself anywhere: make
/// it the last child of a full-height column to keep it at the bottom.
///
/// # Fitting a narrow bar
///
/// When both sides do not fit, the bar makes room in this order:
///
/// 1. The left side is cut down to `left_min` columns (20 unless given), or to its own width if
///    that is less.
/// 2. [`KeyHint`]s placed directly in `right` are hidden whole, the lowest `priority` first and,
///    among equal priorities, the later one first, until the left side at that minimum fits
///    beside what remains.
/// 3. With every hint gone, the left side is cut further.
///
/// A cut left side ends in a muted `…`. Content in `right` other than a `KeyHint` is never hidden,
/// and a hint on the left side, or nested in another box, is cut with the rest of its side rather
/// than hidden. A hint is measured by its box, so a margin in its `style` is not counted.
///
/// `style` is merged over the bar's own style.
#[component]
pub fn StatusBar(
    #[prop(default)] left: Children,
    #[prop(default)] right: Children,
    #[prop(default = 20)] left_min: u16,
    #[prop(default)] style: Style,
) -> View {
    let shape = use_shape();
    let frame = derived(move || {
        let mut frame = Style::new();
        frame.width(Length::Percent(100.0));
        frame.justify_content(JustifyContent::SpaceBetween);
        frame.align_items(AlignItems::Center);
        frame.gap(FlexGap::new(0, GAP));
        frame.flex_shrink(0.0);
        let padding = match shape.get().density {
            Density::Compact => 1,
            Density::Comfortable => 2,
        };
        frame.padding(EdgeInsets::symmetric(padding, 0));
        frame.merge(&style.get());
        frame
    });

    let width = state(None::<u16>);
    let left_width = state(0u16);
    let others = state(None::<u16>);
    let sizes = state(Vec::<HintSize>::new());
    let fitted = derived(move || match width.get() {
        Some(width) => fit(
            width,
            left_width.get(),
            others.get(),
            &sizes.get(),
            left_min.get(),
        ),
        None => Fit::default(),
    });
    provide_context(BarHints(Hints {
        sizes,
        refs: state(Vec::new()),
        others,
        next: Arc::new(AtomicU64::new(0)),
        fit: fitted,
    }));

    let ellipsis = derived(move || {
        let mut style = Style::new();
        style.color(Color::var("--muted-foreground"));
        style.flex_shrink(0.0);
        if !fitted.get().cut {
            style.display(Display::None);
        }
        style
    });

    view! {
        box {
            style: frame.get(),
            on_size_change: move |ev| width.set(Some(ev.width)),
            box {
                style: left_side(),
                box {
                    style: clip(),
                    box {
                        style: unshrinking(),
                        on_size_change: move |ev| left_width.set(ev.width),
                        { left }
                    },
                },
                text("…") { style: ellipsis.get() },
            },
            HintSide { content: right },
        }
    }
}

/// A shortcut hint for a [`StatusBar`]: `key` in bold `--foreground`, then `label` in
/// `--muted-foreground`.
///
/// It only draws the hint; binding the key is up to the caller. `style` is merged over its
/// box, which has no style of its own. In a bar too narrow for every hint, those with the
/// lowest `priority` (0 unless given) are hidden first; see [`StatusBar`].
#[component]
pub fn KeyHint(
    key: String,
    label: String,
    #[prop(default)] priority: i32,
    #[prop(default)] style: Style,
) -> View {
    let hint = node_ref();
    let id = use_context::<Hints>().map(|hints| {
        let id = hints.next.fetch_add(1, Ordering::Relaxed);
        hints.refs.update(|refs| refs.push((id, hint)));
        effect(move || {
            let priority = priority.get();
            let text = (key.get().width() + 1 + label.get().width()) as u16;
            hints
                .sizes
                .update(|sizes| match sizes.iter_mut().find(|size| size.id == id) {
                    Some(size) => {
                        size.priority = priority;
                        size.text = text;
                    }
                    None => sizes.push(HintSize {
                        id,
                        priority,
                        text,
                        extra: 0,
                    }),
                });
        });
        on_cleanup(move || {
            hints
                .refs
                .update(|refs| refs.retain(|(other, _)| *other != id));
            hints
                .sizes
                .update(|sizes| sizes.retain(|size| size.id != id));
        });
        (id, hints.fit)
    });
    let shown = derived(move || id.is_none_or(|(id, fit)| !fit.get().hidden.contains(&id)));

    view! {
        box {
            ref: hint,
            style: {
                let mut style = style.get();
                if !shown.get() {
                    style.display(Display::None);
                }
                style
            },
            text(key.get()) { style: key_style() },
            text(format!(" {}", label.get())) { style: label_style() },
        }
    }
}

/// The right side, which alone provides [`Hints`], so only its hints are hidden to fit.
#[component]
fn HintSide(content: Children) -> View {
    let hints = use_context::<BarHints>().map(|BarHints(hints)| hints);
    if let Some(hints) = hints.clone() {
        provide_context(hints);
    }
    let mut style = side();
    style.flex_shrink(0.0);

    view! {
        box {
            style: style.clone(),
            on_size_change: move |ev| {
                if let Some(hints) = &hints {
                    hints.measure(ev.width);
                }
            },
            { content }
        }
    }
}

/// The bar's hints and what it measured of them, provided to the right side.
#[derive(Clone)]
struct Hints {
    sizes: Signal<Vec<HintSize>>,
    refs: Signal<Vec<(u64, NodeRef)>>,
    /// The right side's width without its hints, or `None` when it holds nothing else.
    others: Signal<Option<u16>>,
    next: Arc<AtomicU64>,
    fit: Derived<Fit>,
}

/// [`Hints`] under another type, so the left side, built in the bar's scope, finds none.
#[derive(Clone)]
struct BarHints(Hints);

impl Hints {
    /// Reads the hints laid out with the right side at `right` columns from the same layout, so
    /// what is left over is the side's other content whichever hints were shown.
    fn measure(&self, right: u16) {
        let refs = untracked(|| self.refs.get());
        let mut sizes = untracked(|| self.sizes.get());
        let mut shown = 0i32;
        let mut count = 0i32;
        for (id, hint) in refs {
            let Some(rect) = hint.layout().map(|layout| layout.rect) else {
                continue;
            };
            if let Some(size) = sizes.iter_mut().find(|size| size.id == id) {
                size.extra = rect.width.saturating_sub(size.text);
            }
            shown += i32::from(rect.width);
            count += 1;
        }
        let others = if count == 0 {
            (right > 0).then_some(right)
        } else {
            let rest = i32::from(right) - shown - i32::from(GAP) * count;
            u16::try_from(rest).ok()
        };
        self.sizes.set(sizes);
        self.others.set(others);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct HintSize {
    id: u64,
    priority: i32,
    /// The width of its key and label.
    text: u16,
    /// What its box adds to `text`, such as padding, as last laid out.
    extra: u16,
}

impl HintSize {
    fn width(&self) -> u16 {
        self.text.saturating_add(self.extra)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Fit {
    hidden: Vec<u64>,
    cut: bool,
}

/// Which hints to hide and whether the left side is cut, in a bar `width` columns wide whose left
/// side is `left` columns wide unshrunk. `others` is the right side's width without hints, `None`
/// when it holds nothing else. The rule is the one [`StatusBar`]'s docs state.
fn fit(width: u16, left: u16, others: Option<u16>, hints: &[HintSize], left_min: u16) -> Fit {
    let right = |shown: &[bool]| -> u32 {
        let widths = hints
            .iter()
            .zip(shown)
            .filter(|(_, shown)| **shown)
            .map(|(hint, _)| u32::from(hint.width()) + u32::from(GAP));
        let total: u32 = widths.sum();
        match others {
            Some(others) => u32::from(others) + total,
            None => total.saturating_sub(u32::from(GAP)),
        }
    };
    let room = |shown: &[bool]| u32::from(width).saturating_sub(u32::from(GAP) + right(shown));

    let mut order: Vec<usize> = (0..hints.len()).collect();
    order.sort_by_key(|&index| (hints[index].priority, std::cmp::Reverse(index)));
    let mut shown = vec![true; hints.len()];
    let least = u32::from(left.min(left_min));
    for index in order {
        if least + u32::from(GAP) + right(&shown) <= u32::from(width) {
            break;
        }
        shown[index] = false;
    }
    Fit {
        hidden: hints
            .iter()
            .zip(&shown)
            .filter(|(_, shown)| !**shown)
            .map(|(hint, _)| hint.id)
            .collect(),
        cut: {
            let room = room(&shown);
            room > 0 && u32::from(left) > room
        },
    }
}

fn side() -> Style {
    let mut style = Style::new();
    style.gap(FlexGap::new(0, GAP));
    style.align_items(AlignItems::Center);
    style
}

fn left_side() -> Style {
    let mut style = Style::new();
    style.align_items(AlignItems::Center);
    style.min_width(Length::Cells(0));
    style
}

fn clip() -> Style {
    let mut style = Style::new();
    style.overflow_x(Overflow::Clip);
    style.min_width(Length::Cells(0));
    style
}

fn unshrinking() -> Style {
    let mut style = side();
    style.flex_shrink(0.0);
    style
}

fn key_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--foreground"));
    style.bold(true);
    style
}

fn label_style() -> Style {
    let mut style = Style::new();
    style.color(Color::var("--muted-foreground"));
    style
}
