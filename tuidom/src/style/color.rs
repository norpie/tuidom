use std::collections::HashMap;
use std::sync::Arc;

use palette::color_difference::Wcag21RelativeContrast;
use palette::{Clamp, IntoColor, Oklch, Srgb};

/// Final color format sent to the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A concrete color in the OKLCH color space, with alpha.
///
/// This is what a [`Color`] evaluates to once variables and node-relative references have been
/// resolved, and it is what [`ResolvedStyle`](super::ResolvedStyle) holds. The engine converts
/// it to RGB only at render time; [`to_rgb`](Self::to_rgb) gives the same conversion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedColor {
    /// Lightness (0–1)
    l: f32,
    /// Chroma (0–~0.37)
    c: f32,
    /// Hue in degrees (0–360)
    h: f32,
    /// Alpha (0–1)
    a: f32,
}

impl ResolvedColor {
    /// White.
    pub fn white() -> Self {
        Self {
            l: 1.0,
            c: 0.0,
            h: 0.0,
            a: 1.0,
        }
    }

    /// Black.
    pub fn black() -> Self {
        Self {
            l: 0.0,
            c: 0.0,
            h: 0.0,
            a: 1.0,
        }
    }

    /// Red.
    pub fn red() -> Self {
        Self::rgb(255, 0, 0)
    }

    /// Green.
    pub fn green() -> Self {
        Self::rgb(0, 255, 0)
    }

    /// Blue.
    pub fn blue() -> Self {
        Self::rgb(0, 0, 255)
    }

    /// Cyan.
    pub fn cyan() -> Self {
        Self::rgb(0, 255, 255)
    }

    /// Magenta.
    pub fn magenta() -> Self {
        Self::rgb(255, 0, 255)
    }

    /// Yellow.
    pub fn yellow() -> Self {
        Self::rgb(255, 255, 0)
    }

    /// Create a color from OKLCH components.
    ///
    /// - `l`: lightness (0–1)
    /// - `c`: chroma (0–~0.37)
    /// - `h`: hue in degrees (0–360)
    pub fn oklch(l: f64, c: f64, h: f64) -> Self {
        Self::new(l as f32, c as f32, h as f32, 1.0)
    }

    /// Create a color from OKLCH with alpha.
    pub fn oklcha(l: f64, c: f64, h: f64, a: f64) -> Self {
        Self::new(l as f32, c as f32, h as f32, a as f32)
    }

    /// Create a color, canonicalizing its hue.
    ///
    /// Hue is an angle, so 400°, 40°, and -320° name one color. Storing it canonically is what
    /// makes two equal colors compare equal and share one [`RgbCache`] entry, however they were
    /// built — sRGB conversion produces hues in -180..180, while an operation may land anywhere.
    fn new(l: f32, c: f32, h: f32, a: f32) -> Self {
        Self {
            l,
            c,
            h: h.rem_euclid(360.0),
            a,
        }
    }

    /// Create an opaque color from sRGB components.
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::from_srgba(r, g, b, 255)
    }

    /// Lightness (0–1).
    pub fn lightness(self) -> f64 {
        self.l.into()
    }

    /// Chroma (0–~0.37).
    pub fn chroma(self) -> f64 {
        self.c.into()
    }

    /// Hue in degrees, from 0 up to 360.
    pub fn hue(self) -> f64 {
        self.h.into()
    }

    /// Alpha (0–1).
    pub fn alpha(self) -> f64 {
        self.a.into()
    }

    /// The sRGB components the terminal is sent for this color, clipped to the sRGB gamut.
    /// Alpha is left out.
    pub fn to_rgb(self) -> (u8, u8, u8) {
        let Rgb { r, g, b, .. } = color_to_rgb(self);
        (r, g, b)
    }

    /// Create a [`ResolvedColor`] from sRGB components and an alpha byte.
    pub(crate) fn from_srgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        let srgb: Srgb = Srgb::new(r, g, b).into_format();
        let oklch: Oklch = srgb.into_color();
        Self::new(
            oklch.l,
            oklch.chroma,
            oklch.hue.into_degrees(),
            f32::from(a) / 255.0,
        )
    }

    /// Whether this color has no meaningful hue, so mixing must borrow the other color's.
    fn is_achromatic(self) -> bool {
        self.c <= ACHROMATIC_CHROMA
    }

    /// Blend toward `other`, component-wise in OKLCH.
    pub(crate) fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);

        // A gray has no hue to interpolate, so interpolating one would swing the result through
        // unrelated hues: mixing white into blue would pass through green. Borrow the other
        // color's hue instead, and let chroma alone carry the transition.
        let (from, to) = match (self.is_achromatic(), other.is_achromatic()) {
            (true, false) => (other.h, other.h),
            (false, true) => (self.h, self.h),
            _ => (self.h, other.h),
        };

        // Take the short way around the hue circle.
        let mut delta = to.rem_euclid(360.0) - from.rem_euclid(360.0);
        if delta > 180.0 {
            delta -= 360.0;
        } else if delta < -180.0 {
            delta += 360.0;
        }

        Self {
            l: lerp(self.l, other.l, t),
            c: lerp(self.c, other.c, t),
            h: (from + delta * t).rem_euclid(360.0),
            a: lerp(self.a, other.a, t),
        }
    }

    /// Whichever of `a` and `b` has the higher WCAG 2 contrast ratio against this color, `a`
    /// on a tie.
    fn more_readable(self, a: Self, b: Self) -> Self {
        let base = self.clipped_srgb();
        let against_a = base.relative_contrast(a.clipped_srgb());
        let against_b = base.relative_contrast(b.clipped_srgb());
        if against_b > against_a { b } else { a }
    }

    /// This color as the terminal shows it: in sRGB, clipped to its gamut, alpha ignored.
    fn clipped_srgb(self) -> Srgb {
        let srgb: Srgb = Oklch::new(self.l, self.c, self.h).into_color();
        srgb.clamp()
    }
}

/// Chroma at or below which a color is a gray and its hue carries no information.
const ACHROMATIC_CHROMA: f32 = 1e-4;

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// An operation applied to a [`Color`], evaluated during style resolution.
#[derive(Debug, Clone, PartialEq)]
enum ColorOp {
    /// Raise lightness by an absolute amount.
    Lighten(f32),
    /// Lower lightness by an absolute amount.
    Darken(f32),
    /// Replace lightness.
    WithLightness(f32),
    /// Replace chroma.
    WithChroma(f32),
    /// Replace hue, in degrees.
    WithHue(f32),
    /// Replace alpha.
    WithAlpha(f32),
    /// Blend toward another color, `t` of the way.
    Mix {
        /// The color to blend toward. Itself an expression, so you can mix two variables.
        other: Color,
        /// How far to blend, 0–1.
        t: f32,
    },
    /// Replace with black or white, whichever has the higher contrast against this color.
    Contrast,
    /// Replace with whichever of two colors has the higher contrast against this color.
    ContrastBetween {
        /// The first candidate, chosen on a tie.
        a: Color,
        /// The second candidate.
        b: Color,
    },
}

impl ColorOp {
    /// Apply this operation to a concrete color.
    ///
    /// Returns `None` when the operation names something unresolvable — only [`Mix`] and
    /// [`ContrastBetween`], whose operands are themselves expressions, can do that.
    ///
    /// [`Mix`]: ColorOp::Mix
    /// [`ContrastBetween`]: ColorOp::ContrastBetween
    fn apply(&self, base: ResolvedColor, ctx: &ColorContext) -> Option<ResolvedColor> {
        Some(match self {
            // Lightness steps are absolute rather than proportional: OKLCH's L is perceptually
            // uniform, which is the whole reason for the color space, so `darken(0.1)` should be
            // the same visual step wherever it starts from.
            Self::Lighten(amount) => ResolvedColor {
                l: (base.l + amount).clamp(0.0, 1.0),
                ..base
            },
            Self::Darken(amount) => ResolvedColor {
                l: (base.l - amount).clamp(0.0, 1.0),
                ..base
            },
            Self::WithLightness(l) => ResolvedColor {
                l: l.clamp(0.0, 1.0),
                ..base
            },
            // Chroma has no fixed ceiling — the sRGB conversion gamut-clips it at render time.
            Self::WithChroma(c) => ResolvedColor {
                c: c.max(0.0),
                ..base
            },
            Self::WithHue(h) => ResolvedColor {
                h: h.rem_euclid(360.0),
                ..base
            },
            Self::WithAlpha(a) => ResolvedColor {
                a: a.clamp(0.0, 1.0),
                ..base
            },
            Self::Mix { other, t } => base.mix(other.eval(ctx)?, *t),
            Self::Contrast => base.more_readable(ResolvedColor::white(), ResolvedColor::black()),
            Self::ContrastBetween { a, b } => base.more_readable(a.eval(ctx)?, b.eval(ctx)?),
        })
    }
}

impl Default for ResolvedColor {
    fn default() -> Self {
        Self::black()
    }
}

/// A color as written in a [`Style`](crate::style::Style).
///
/// A color is an expression, not a value: it can name a variable or refer to the node it is used
/// on, neither of which means anything until the style is resolved against a specific node. It
/// evaluates to a [`ResolvedColor`] during style resolution.
///
/// # Creating colors
///
/// ```
/// # use tuidom::style::Color;
/// let white = Color::white();
/// let blue = Color::oklch(0.55, 0.20, 260.0);
/// let from_rgb = Color::rgb(30, 30, 46);
/// let variable = Color::var("--primary");
/// let readable = Color::current_bg().contrast();
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Color(Expr);

/// What a [`Color`] says. Cloning never allocates, and the type stays small, since styles and
/// other containers hold colors by the thousand.
#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Literal(ResolvedColor),
    Var(Arc<str>),
    CurrentBg,
    CurrentFg,
    Derived(Arc<Derived>),
}

/// Another color with an operation applied to it.
#[derive(Debug, PartialEq)]
struct Derived {
    base: Color,
    op: ColorOp,
}

/// What a [`Color`] expression is evaluated against.
///
/// A color expression means nothing on its own — it names variables that only exist relative to
/// some node in the tree. This is that node's view.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ColorContext<'a> {
    /// The variables in scope, inherited from ancestors and the document.
    pub vars: &'a HashMap<String, ResolvedColor>,
    /// What [`Color::current_bg`] resolves to here.
    pub current_bg: ResolvedColor,
    /// What [`Color::current_fg`] resolves to here.
    pub current_fg: ResolvedColor,
}

impl Color {
    /// White.
    pub fn white() -> Self {
        ResolvedColor::white().into()
    }

    /// Black.
    pub fn black() -> Self {
        ResolvedColor::black().into()
    }

    /// Red.
    pub fn red() -> Self {
        ResolvedColor::red().into()
    }

    /// Green.
    pub fn green() -> Self {
        ResolvedColor::green().into()
    }

    /// Blue.
    pub fn blue() -> Self {
        ResolvedColor::blue().into()
    }

    /// Cyan.
    pub fn cyan() -> Self {
        ResolvedColor::cyan().into()
    }

    /// Magenta.
    pub fn magenta() -> Self {
        ResolvedColor::magenta().into()
    }

    /// Yellow.
    pub fn yellow() -> Self {
        ResolvedColor::yellow().into()
    }

    /// Create a color from OKLCH components.
    ///
    /// - `l`: lightness (0–1)
    /// - `c`: chroma (0–~0.37)
    /// - `h`: hue in degrees (0–360)
    pub fn oklch(l: f64, c: f64, h: f64) -> Self {
        ResolvedColor::oklch(l, c, h).into()
    }

    /// Create a color from OKLCH with alpha.
    pub fn oklcha(l: f64, c: f64, h: f64, a: f64) -> Self {
        ResolvedColor::oklcha(l, c, h, a).into()
    }

    /// Create an opaque color from sRGB components.
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        ResolvedColor::rgb(r, g, b).into()
    }

    /// Reference a named color variable.
    ///
    /// The name resolves against the variable scope of whatever node the style is used on:
    /// variables declared on the node's ancestors, falling back to the document's. A name nothing
    /// defines makes the whole expression unresolvable, and the property using it falls back to
    /// its default.
    pub fn var(name: impl Into<String>) -> Self {
        Self(Expr::Var(name.into().into()))
    }

    /// The background the node sits on: its own if it has one, otherwise the nearest ancestor's,
    /// falling back to the document's declared terminal background.
    pub fn current_bg() -> Self {
        Self(Expr::CurrentBg)
    }

    /// The node's own resolved foreground color.
    pub fn current_fg() -> Self {
        Self(Expr::CurrentFg)
    }

    /// Apply an operation to this color, producing a derived color.
    fn derive(self, op: ColorOp) -> Self {
        Self(Expr::Derived(Arc::new(Derived { base: self, op })))
    }

    /// Raise lightness by an absolute amount.
    pub fn lighten(self, amount: f64) -> Self {
        self.derive(ColorOp::Lighten(amount as f32))
    }

    /// Lower lightness by an absolute amount.
    pub fn darken(self, amount: f64) -> Self {
        self.derive(ColorOp::Darken(amount as f32))
    }

    /// Replace lightness (0–1).
    pub fn with_lightness(self, l: f64) -> Self {
        self.derive(ColorOp::WithLightness(l as f32))
    }

    /// Replace chroma (0–~0.37).
    pub fn with_chroma(self, c: f64) -> Self {
        self.derive(ColorOp::WithChroma(c as f32))
    }

    /// Replace hue, in degrees.
    pub fn with_hue(self, h: f64) -> Self {
        self.derive(ColorOp::WithHue(h as f32))
    }

    /// Replace alpha (0–1).
    pub fn with_alpha(self, a: f64) -> Self {
        self.derive(ColorOp::WithAlpha(a as f32))
    }

    /// Blend toward another color, `t` of the way (0–1).
    pub fn mix(self, other: Color, t: f64) -> Self {
        self.derive(ColorOp::Mix { other, t: t as f32 })
    }

    /// Black or white, whichever is more readable on this color.
    ///
    /// Readability is the WCAG 2 contrast ratio, measured on both colors as the terminal shows
    /// them: clipped to sRGB, with this color's alpha ignored. White wins a tie. Use it for text
    /// on a background chosen elsewhere: `Color::current_bg().contrast()`.
    pub fn contrast(self) -> Self {
        self.derive(ColorOp::Contrast)
    }

    /// Whichever of `a` and `b` is more readable on this color, measured as by
    /// [`contrast`](Color::contrast). `a` wins a tie, and the winner keeps its own alpha.
    ///
    /// The candidates are expressions, so a theme can offer its own text colors:
    /// `Color::current_bg().contrast_between(Color::var("--foreground"), Color::var("--background"))`.
    pub fn contrast_between(self, a: Color, b: Color) -> Self {
        self.derive(ColorOp::ContrastBetween { a, b })
    }

    /// Evaluate this color to a concrete [`ResolvedColor`] against a node's context.
    ///
    /// `None` means the expression names something that does not resolve.
    pub(crate) fn eval(&self, ctx: &ColorContext) -> Option<ResolvedColor> {
        match &self.0 {
            Expr::Literal(color) => Some(*color),
            Expr::Var(name) => ctx.vars.get(&**name).copied(),
            Expr::CurrentBg => Some(ctx.current_bg),
            Expr::CurrentFg => Some(ctx.current_fg),
            Expr::Derived(derived) => derived.op.apply(derived.base.eval(ctx)?, ctx),
        }
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::black()
    }
}

impl From<ResolvedColor> for Color {
    fn from(color: ResolvedColor) -> Self {
        Self(Expr::Literal(color))
    }
}

// ---------------------------------------------------------------------------
// Conversion cache
// ---------------------------------------------------------------------------

/// Entries past which [`RgbCache::trim`] empties the cache. Canvas and image cells can each
/// bring a color of their own, so without a bound the cache grows with every picture shown.
const RGB_CACHE_LIMIT: usize = 4096;

/// Read-through cache for converting resolved colors to terminal RGB.
#[derive(Debug, Default)]
pub(crate) struct RgbCache {
    entries: HashMap<CacheKey, Rgb>,
}

impl RgbCache {
    /// Create an empty RGB cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Convert to terminal-ready RGB, caching repeated conversions.
    pub fn resolve(&mut self, color: ResolvedColor) -> Rgb {
        let key = CacheKey::from(color);
        if let Some(&rgb) = self.entries.get(&key) {
            return rgb;
        }

        let rgb = color_to_rgb(color);
        self.entries.insert(key, rgb);
        rgb
    }

    /// Empty the cache once it holds more than [`RGB_CACHE_LIMIT`] entries. Called between
    /// frames, so a frame's own lookups still hit.
    pub fn trim(&mut self) {
        if self.entries.len() > RGB_CACHE_LIMIT {
            self.entries.clear();
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    l: u32,
    c: u32,
    h: u32,
    a: u32,
}

impl From<ResolvedColor> for CacheKey {
    fn from(color: ResolvedColor) -> Self {
        Self {
            l: color.l.to_bits(),
            c: color.c.to_bits(),
            h: color.h.to_bits(),
            a: color.a.to_bits(),
        }
    }
}

fn color_to_rgb(color: ResolvedColor) -> Rgb {
    let oklch = Oklch::new(color.l, color.c, color.h);
    let srgb: Srgb = oklch.into_color();
    let srgb_u8: Srgb<u8> = srgb.into_format();

    Rgb {
        r: srgb_u8.red,
        g: srgb_u8.green,
        b: srgb_u8.blue,
        a: (color.a * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_is_white() {
        let mut cache = RgbCache::new();
        let rgb = cache.resolve(ResolvedColor::white());
        assert_eq!(rgb.r, 255);
        assert_eq!(rgb.g, 255);
        assert_eq!(rgb.b, 255);
    }

    #[test]
    fn black_is_black() {
        let mut cache = RgbCache::new();
        let rgb = cache.resolve(ResolvedColor::black());
        assert_eq!(rgb.r, 0);
        assert_eq!(rgb.g, 0);
        assert_eq!(rgb.b, 0);
    }

    #[test]
    fn named_colors_roundtrip() {
        // Colors defined from sRGB should convert back correctly.
        let mut cache = RgbCache::new();
        for (color, r, g, b) in [
            (ResolvedColor::red(), 255, 0, 0),
            (ResolvedColor::green(), 0, 255, 0),
            (ResolvedColor::blue(), 0, 0, 255),
            (ResolvedColor::cyan(), 0, 255, 255),
            (ResolvedColor::magenta(), 255, 0, 255),
            (ResolvedColor::yellow(), 255, 255, 0),
        ] {
            let rgb = cache.resolve(color);
            assert_eq!((rgb.r, rgb.g, rgb.b), (r, g, b), "color: {color:?}");
        }
    }

    #[test]
    fn cache_hit() {
        let c = ResolvedColor::oklch(0.5, 0.1, 180.0);
        let mut cache = RgbCache::new();

        let rgb1 = cache.resolve(c);
        let rgb2 = cache.resolve(c);

        assert_eq!(rgb1, rgb2);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn trimming_empties_the_cache_only_past_its_limit() {
        let mut cache = RgbCache::new();
        let gray = |i: usize| ResolvedColor::oklch(i as f64 / 10_000.0, 0.0, 0.0);
        for i in 0..RGB_CACHE_LIMIT {
            cache.resolve(gray(i));
        }
        cache.trim();
        assert_eq!(cache.len(), RGB_CACHE_LIMIT);

        cache.resolve(gray(RGB_CACHE_LIMIT));
        cache.trim();
        assert_eq!(cache.len(), 0);
    }

    fn eval_in(color: &Color, vars: &HashMap<String, ResolvedColor>) -> Option<ResolvedColor> {
        color.eval(&ColorContext {
            vars,
            current_bg: ResolvedColor::black(),
            current_fg: ResolvedColor::white(),
        })
    }

    fn eval(color: Color) -> ResolvedColor {
        eval_in(&color, &HashMap::new()).expect("expression should resolve")
    }

    #[test]
    fn literal_colors_evaluate_to_themselves() {
        assert_eq!(eval(Color::red()), ResolvedColor::red());
        assert_eq!(
            eval(Color::oklcha(0.5, 0.1, 180.0, 0.5)),
            ResolvedColor::oklcha(0.5, 0.1, 180.0, 0.5)
        );
    }

    #[test]
    fn rgb_reads_back_as_it_was_given() {
        for (r, g, b) in [
            (0, 0, 0),
            (255, 255, 255),
            (30, 30, 46),
            (205, 214, 244),
            (18, 128, 255),
            (1, 2, 3),
        ] {
            assert_eq!(ResolvedColor::rgb(r, g, b).to_rgb(), (r, g, b));
            assert_eq!(
                eval(Color::rgb(r, g, b)),
                ResolvedColor::rgb(r, g, b),
                "rgb({r}, {g}, {b})"
            );
        }
    }

    #[test]
    fn components_read_back_with_the_hue_canonical() {
        let color = ResolvedColor::oklcha(0.55, 0.2, 400.0, 0.25);
        for (read, given) in [
            (color.lightness(), 0.55),
            (color.chroma(), 0.2),
            (color.hue(), 40.0),
            (color.alpha(), 0.25),
        ] {
            assert!((read - given).abs() < 1e-6, "read {read}, given {given}");
        }
    }

    #[test]
    fn a_variable_resolves_from_the_scope() {
        let vars = HashMap::from([("--primary".to_string(), ResolvedColor::red())]);
        assert_eq!(
            eval_in(&Color::var("--primary"), &vars),
            Some(ResolvedColor::red())
        );
    }

    #[test]
    fn an_undefined_variable_makes_the_whole_expression_unresolvable() {
        let vars = HashMap::new();
        assert_eq!(eval_in(&Color::var("--nope"), &vars), None);
        // Not "darken of some fallback" — a typo'd name must not half-apply a derivation.
        assert_eq!(eval_in(&Color::var("--nope").darken(0.1), &vars), None);
        assert_eq!(
            eval_in(&Color::white().mix(Color::var("--nope"), 0.5), &vars),
            None
        );
    }

    #[test]
    fn derivations_apply_to_variables() {
        let vars = HashMap::from([(
            "--primary".to_string(),
            ResolvedColor::oklch(0.5, 0.1, 180.0),
        )]);
        let resolved = eval_in(&Color::var("--primary").darken(0.2), &vars)
            .expect("defined variable should resolve");
        assert!((resolved.l - 0.3).abs() < 1e-6);
    }

    #[test]
    fn hue_is_stored_canonically() {
        // One hue, three spellings. They must be one color — otherwise equal colors compare
        // unequal and the RGB cache holds a duplicate entry for each spelling.
        assert_eq!(
            ResolvedColor::oklch(0.5, 0.1, 400.0),
            ResolvedColor::oklch(0.5, 0.1, 40.0)
        );
        assert_eq!(
            ResolvedColor::oklch(0.5, 0.1, -320.0),
            ResolvedColor::oklch(0.5, 0.1, 40.0)
        );
    }

    #[test]
    fn lighten_and_darken_step_lightness() {
        let base = Color::oklch(0.5, 0.1, 180.0);
        assert_eq!(eval(base.clone().lighten(0.2)).l, 0.7);
        assert_eq!(eval(base.darken(0.2)).l, 0.3);
    }

    #[test]
    fn lightness_steps_clamp_at_the_ends() {
        assert_eq!(eval(Color::oklch(0.9, 0.1, 180.0).lighten(0.5)).l, 1.0);
        assert_eq!(eval(Color::oklch(0.1, 0.1, 180.0).darken(0.5)).l, 0.0);
    }

    #[test]
    fn with_operations_replace_single_components() {
        let base = Color::oklch(0.5, 0.1, 180.0);
        assert_eq!(eval(base.clone().with_lightness(0.8)).l, 0.8);
        assert_eq!(eval(base.clone().with_chroma(0.2)).c, 0.2);
        assert_eq!(eval(base.clone().with_alpha(0.25)).a, 0.25);
        // Hue wraps rather than clamping — 400° is 40°.
        assert_eq!(eval(base.with_hue(400.0)).h, 40.0);
    }

    #[test]
    fn derivations_chain() {
        let derived = Color::oklch(0.5, 0.1, 180.0)
            .darken(0.2)
            .with_alpha(0.5)
            .lighten(0.1);
        let resolved = eval(derived);
        assert!((resolved.l - 0.4).abs() < 1e-6);
        assert_eq!(resolved.a, 0.5);
    }

    #[test]
    fn mix_interpolates_component_wise() {
        let a = Color::oklcha(0.2, 0.0, 0.0, 1.0);
        let b = Color::oklcha(0.8, 0.0, 0.0, 0.0);
        let mixed = eval(a.mix(b, 0.5));
        assert!((mixed.l - 0.5).abs() < 1e-6);
        assert!((mixed.a - 0.5).abs() < 1e-6);
    }

    #[test]
    fn mix_takes_the_short_way_around_the_hue_circle() {
        // 350° to 10° is 20° forward, not 340° backward.
        let mixed = eval(Color::oklch(0.5, 0.1, 350.0).mix(Color::oklch(0.5, 0.1, 10.0), 0.5));
        assert!((mixed.h - 0.0).abs() < 1e-4, "hue was {}", mixed.h);
    }

    #[test]
    fn mixing_with_a_gray_keeps_the_chromatic_hue() {
        // A gray has no hue. Interpolating its nominal 0° would swing the result through unrelated
        // hues — white mixed into blue would come out green — so chroma alone carries the mix.
        let blue = ResolvedColor::blue();
        let mixed = eval(Color::white().mix(Color::blue(), 0.5));
        assert!(
            (mixed.h - blue.h).abs() < 1e-4,
            "expected blue's hue {}, got {}",
            blue.h,
            mixed.h
        );
        assert!((mixed.c - blue.c / 2.0).abs() < 1e-6);
    }

    #[test]
    fn mix_clamps_its_ratio() {
        let a = Color::oklch(0.2, 0.0, 0.0);
        let b = Color::oklch(0.8, 0.0, 0.0);
        assert_eq!(eval(a.clone().mix(b.clone(), 2.0)).l, 0.8);
        assert_eq!(eval(a.mix(b, -1.0)).l, 0.2);
    }

    #[test]
    fn contrast_picks_black_on_light_colors_and_white_on_dark_ones() {
        assert_eq!(
            eval(Color::oklch(0.9, 0.0, 0.0).contrast()),
            ResolvedColor::black()
        );
        assert_eq!(eval(Color::yellow().contrast()), ResolvedColor::black());
        assert_eq!(
            eval(Color::oklch(0.2, 0.0, 0.0).contrast()),
            ResolvedColor::white()
        );
        assert_eq!(eval(Color::blue().contrast()), ResolvedColor::white());
    }

    #[test]
    fn contrast_follows_luminance_where_lightness_disagrees() {
        // The green is darker in OKLCH than the gray, yet brighter by WCAG luminance, so no
        // lightness threshold picks the same as the contrast ratio for both.
        let green = ResolvedColor::rgb(0, 140, 0);
        let gray = ResolvedColor::rgb(116, 116, 116);
        assert!(green.l < gray.l);
        assert_eq!(eval(Color::from(green).contrast()), ResolvedColor::black());
        assert_eq!(eval(Color::from(gray).contrast()), ResolvedColor::white());
    }

    #[test]
    fn contrast_between_picks_the_more_readable_candidate() {
        let light = Color::oklch(0.985, 0.0, 0.0);
        let dark = Color::oklch(0.145, 0.0, 0.0);
        let on = |base: Color| eval(base.contrast_between(light.clone(), dark.clone()));
        assert_eq!(
            on(Color::oklch(0.205, 0.0, 0.0)),
            ResolvedColor::oklch(0.985, 0.0, 0.0)
        );
        assert_eq!(
            on(Color::oklch(0.922, 0.0, 0.0)),
            ResolvedColor::oklch(0.145, 0.0, 0.0)
        );
    }

    #[test]
    fn contrast_between_fails_when_a_candidate_does_not_resolve() {
        let vars = HashMap::from([("--light".to_string(), ResolvedColor::white())]);
        let picked = Color::black().contrast_between(Color::var("--light"), Color::var("--nope"));
        assert_eq!(eval_in(&picked, &vars), None);
    }

    #[test]
    fn contrast_between_keeps_the_first_candidate_on_a_tie() {
        let faint = Color::oklcha(1.0, 0.0, 0.0, 0.5);
        let picked = eval(Color::black().contrast_between(faint, Color::white()));
        assert_eq!(picked, ResolvedColor::oklcha(1.0, 0.0, 0.0, 0.5));
    }

    #[test]
    fn contrast_ignores_the_base_alpha() {
        let faint_light = Color::oklcha(0.9, 0.0, 0.0, 0.1);
        assert_eq!(eval(faint_light.contrast()), ResolvedColor::black());
    }
}
