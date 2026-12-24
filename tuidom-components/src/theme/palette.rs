use tuidom::Document;
use tuidom::style::{Color, Style};

/// The colors a theme declares, one per color variable components reference.
///
/// The names follow shadcn's theme variables, with a few added. A `*_foreground` color is for
/// text drawn on the color it is paired with; `--foreground`, `--muted-foreground` and
/// `--faint-foreground` are the three text levels.
///
/// Fields may be added, so end a literal in `..Default::default()` or another base.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    /// `--background`: the root surface.
    pub background: Color,
    /// `--foreground`: default text.
    pub foreground: Color,
    /// `--card`: the surface a step off the background, for panels and modal bodies.
    pub card: Color,
    /// `--card-foreground`.
    pub card_foreground: Color,
    /// `--popover`: the elevated surface a step off `--card`, for dropdowns, menus, tooltips,
    /// and toasts.
    pub popover: Color,
    /// `--popover-foreground`.
    pub popover_foreground: Color,
    /// `--primary`: the theme's one strong color, for the main action and selected state.
    pub primary: Color,
    /// `--primary-foreground`.
    pub primary_foreground: Color,
    /// `--secondary`: lower-emphasis actions and bars.
    pub secondary: Color,
    /// `--secondary-foreground`.
    pub secondary_foreground: Color,
    /// `--muted`: tracks and disabled fills.
    pub muted: Color,
    /// `--muted-foreground`: the second text level, for hints, descriptions and labels.
    pub muted_foreground: Color,
    /// `--faint-foreground`: the third text level, for separators and text meant to recede.
    /// Readable, but below body-text contrast. Not one of shadcn's variables.
    pub faint_foreground: Color,
    /// `--accent`: the hovered or highlighted row.
    pub accent: Color,
    /// `--accent-foreground`.
    pub accent_foreground: Color,
    /// `--destructive`: dangerous actions and errors.
    pub destructive: Color,
    /// `--success`. Not one of shadcn's variables.
    pub success: Color,
    /// `--warning`. Not one of shadcn's variables.
    pub warning: Color,
    /// `--border`: dividers and container borders.
    pub border: Color,
    /// `--input`: borders of input controls.
    pub input: Color,
    /// `--ring`: the focus indicator.
    pub ring: Color,
    /// `--chart-1`: the first chart series.
    pub chart_1: Color,
    /// `--chart-2`: the second chart series.
    pub chart_2: Color,
    /// `--chart-3`: the third chart series.
    pub chart_3: Color,
    /// `--chart-4`: the fourth chart series.
    pub chart_4: Color,
    /// `--chart-5`: the fifth chart series.
    pub chart_5: Color,
}

impl Palette {
    /// The native dark palette: a near-black base with flat panels and popups a step lighter
    /// each, three text levels, and one purple `--primary` for the main action, selection and
    /// focus. The surfaces carry a faint violet tint over the neutral base.
    pub fn dark() -> Self {
        let primary = Color::oklch(0.674, 0.1945, 295.27);
        Self {
            background: Color::oklch(0.168, 0.0, 0.0),
            foreground: Color::oklch(0.9, 0.0, 0.0),
            card: Color::oklch(0.215, 0.014, 290.0),
            card_foreground: Color::oklch(0.9, 0.0, 0.0),
            popover: Color::oklch(0.26, 0.018, 290.0),
            popover_foreground: Color::oklch(0.9, 0.0, 0.0),
            primary: primary.clone(),
            primary_foreground: Color::oklch(0.168, 0.0, 0.0),
            secondary: Color::oklch(0.3, 0.018, 290.0),
            secondary_foreground: Color::oklch(0.9, 0.0, 0.0),
            muted: Color::oklch(0.25, 0.014, 290.0),
            muted_foreground: Color::oklch(0.68, 0.012, 290.0),
            faint_foreground: Color::oklch(0.5, 0.015, 290.0),
            accent: Color::oklch(0.29, 0.02, 290.0),
            accent_foreground: Color::oklch(0.9, 0.0, 0.0),
            destructive: Color::oklch(0.66, 0.19, 23.0),
            success: Color::oklch(0.72, 0.15, 150.0),
            warning: Color::oklch(0.8, 0.14, 80.0),
            border: Color::oklch(0.34, 0.018, 290.0),
            input: Color::oklch(0.26, 0.018, 290.0),
            ring: primary.clone(),
            chart_1: primary,
            chart_2: Color::oklch(0.7, 0.14, 230.0),
            chart_3: Color::oklch(0.74, 0.14, 165.0),
            chart_4: Color::oklch(0.8, 0.14, 80.0),
            chart_5: Color::oklch(0.8, 0.177, 324.0),
        }
    }

    /// The native light palette, with the dark one's roles: an off-white base with panels and
    /// popups a step darker each, and a deeper purple `--primary` that keeps its contrast on white.
    pub fn light() -> Self {
        let primary = Color::oklch(0.54, 0.22, 295.27);
        Self {
            background: Color::oklch(0.985, 0.0, 0.0),
            foreground: Color::oklch(0.2, 0.0, 0.0),
            card: Color::oklch(0.955, 0.008, 290.0),
            card_foreground: Color::oklch(0.2, 0.0, 0.0),
            popover: Color::oklch(0.925, 0.01, 290.0),
            popover_foreground: Color::oklch(0.2, 0.0, 0.0),
            primary: primary.clone(),
            primary_foreground: Color::oklch(0.985, 0.0, 0.0),
            secondary: Color::oklch(0.9, 0.012, 290.0),
            secondary_foreground: Color::oklch(0.2, 0.0, 0.0),
            muted: Color::oklch(0.93, 0.008, 290.0),
            muted_foreground: Color::oklch(0.48, 0.012, 290.0),
            faint_foreground: Color::oklch(0.68, 0.012, 290.0),
            accent: Color::oklch(0.905, 0.014, 290.0),
            accent_foreground: Color::oklch(0.2, 0.0, 0.0),
            destructive: Color::oklch(0.56, 0.21, 25.0),
            success: Color::oklch(0.55, 0.15, 150.0),
            warning: Color::oklch(0.6, 0.14, 65.0),
            border: Color::oklch(0.86, 0.012, 290.0),
            input: Color::oklch(0.925, 0.01, 290.0),
            ring: primary.clone(),
            chart_1: primary,
            chart_2: Color::oklch(0.55, 0.14, 235.0),
            chart_3: Color::oklch(0.56, 0.13, 160.0),
            chart_4: Color::oklch(0.66, 0.15, 65.0),
            chart_5: Color::oklch(0.6, 0.2, 340.0),
        }
    }

    /// Each variable name with its color.
    pub fn vars(&self) -> impl Iterator<Item = (&'static str, &Color)> {
        [
            ("--background", &self.background),
            ("--foreground", &self.foreground),
            ("--card", &self.card),
            ("--card-foreground", &self.card_foreground),
            ("--popover", &self.popover),
            ("--popover-foreground", &self.popover_foreground),
            ("--primary", &self.primary),
            ("--primary-foreground", &self.primary_foreground),
            ("--secondary", &self.secondary),
            ("--secondary-foreground", &self.secondary_foreground),
            ("--muted", &self.muted),
            ("--muted-foreground", &self.muted_foreground),
            ("--faint-foreground", &self.faint_foreground),
            ("--accent", &self.accent),
            ("--accent-foreground", &self.accent_foreground),
            ("--destructive", &self.destructive),
            ("--success", &self.success),
            ("--warning", &self.warning),
            ("--border", &self.border),
            ("--input", &self.input),
            ("--ring", &self.ring),
            ("--chart-1", &self.chart_1),
            ("--chart-2", &self.chart_2),
            ("--chart-3", &self.chart_3),
            ("--chart-4", &self.chart_4),
            ("--chart-5", &self.chart_5),
        ]
        .into_iter()
    }

    pub(crate) fn declare_on_document(&self, doc: &Document) {
        for (name, color) in self.vars() {
            doc.set_color_var(name, color.clone());
        }
    }

    pub(crate) fn declare_on(&self, style: &mut Style) {
        for (name, color) in self.vars() {
            style.color_var(name, color.clone());
        }
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::dark()
    }
}
