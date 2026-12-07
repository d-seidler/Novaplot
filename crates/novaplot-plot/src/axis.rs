//! Axes: scale, range, ticks, tick labels, title and grid lines.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::{Dash, Font, LineStyle};

/// How data values map to positions along an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Scale {
    /// Linear.
    #[default]
    Linear,
    /// Base-10 logarithm.
    Log10,
    /// Natural logarithm.
    Ln,
    /// Base-2 logarithm.
    Log2,
    /// 1/x (positive values only).
    Reciprocal,
    /// Normal probability scale: values are percentages (0–100, exclusive) mapped through the
    /// normal quantile function, so normally distributed cumulative data lies on a straight line.
    Probability,
    /// Logit scale ln(p / (1 − p)) for fractions 0–1 (exclusive).
    Logit,
    /// Symmetric logarithm sign(x)·log₁₀(1 + |x|/c): linear near zero, logarithmic far from it,
    /// valid for negative values too. `c` is [`Axis::linear_threshold`].
    SymLog,
    /// Square root (values ≥ 0).
    Sqrt,
    /// Linear time axis: values are seconds since 1970-01-01 00:00 UTC (the representation of
    /// date/time columns), ticks fall on calendar units and labels show dates and times.
    DateTime,
    /// User formulas [`Axis::custom_forward`] and [`Axis::custom_inverse`] (see
    /// [`crate::CustomScale`]). On its own, without the formulas, it behaves like linear.
    Custom,
}

choice_enum!(Scale {
    Linear => ("linear", "Linear"),
    Log10 => ("log10", "Log₁₀"),
    Ln => ("ln", "Ln"),
    Log2 => ("log2", "Log₂"),
    Reciprocal => ("reciprocal", "Reciprocal 1/x"),
    Probability => ("probability", "Probability (%)"),
    Logit => ("logit", "Logit"),
    SymLog => ("symlog", "Symmetric log"),
    Sqrt => ("sqrt", "Square root"),
    DateTime => ("datetime", "Date/time"),
    Custom => ("custom", "Custom formula"),
});

impl Scale {
    /// Maps a data value to the linear "screen" domain. NaN if the value is invalid for this scale.
    /// Uses a linear threshold of 1 for [`Scale::SymLog`]; see [`Scale::forward_with`].
    pub fn forward(self, v: f64) -> f64 {
        self.forward_with(v, 1.0)
    }

    /// Inverse of [`Scale::forward`].
    pub fn inverse(self, t: f64) -> f64 {
        self.inverse_with(t, 1.0)
    }

    /// Like [`Scale::forward`] with the linear threshold `c` of [`Scale::SymLog`] (non-positive
    /// or non-finite `c` counts as 1).
    pub fn forward_with(self, v: f64, c: f64) -> f64 {
        match self {
            Scale::Linear | Scale::DateTime | Scale::Custom => v,
            Scale::Log10 if v > 0.0 => v.log10(),
            Scale::Ln if v > 0.0 => v.ln(),
            Scale::Log2 if v > 0.0 => v.log2(),
            Scale::Reciprocal if v > 0.0 => 1.0 / v,
            Scale::Probability if v > 0.0 && v < 100.0 => normal_quantile(v / 100.0),
            Scale::Logit if v > 0.0 && v < 1.0 => (v / (1.0 - v)).ln(),
            Scale::SymLog if v.is_finite() => v.signum() * (v.abs() / threshold(c)).ln_1p() / LN_10,
            Scale::Sqrt if v >= 0.0 => v.sqrt(),
            _ => f64::NAN,
        }
    }

    /// Inverse of [`Scale::forward_with`].
    pub fn inverse_with(self, t: f64, c: f64) -> f64 {
        match self {
            Scale::Linear | Scale::DateTime | Scale::Custom => t,
            Scale::Log10 => 10f64.powf(t),
            Scale::Ln => t.exp(),
            Scale::Log2 => 2f64.powf(t),
            Scale::Reciprocal => 1.0 / t,
            Scale::Probability => normal_cdf(t) * 100.0,
            Scale::Logit => 1.0 / (1.0 + (-t).exp()),
            Scale::SymLog => t.signum() * threshold(c) * (t.abs() * LN_10).exp_m1(),
            Scale::Sqrt if t >= 0.0 => t * t,
            Scale::Sqrt => f64::NAN,
        }
    }

    /// `true` if `v` lies in the domain of the scale (e.g. positive for log).
    pub fn is_valid(self, v: f64) -> bool {
        v.is_finite() && self.forward(v).is_finite()
    }

    /// Range of an axis without data.
    pub fn default_range(self) -> (f64, f64) {
        match self {
            Scale::Log10 | Scale::Ln | Scale::Log2 | Scale::Reciprocal => (1.0, 10.0),
            Scale::Probability => (1.0, 99.0),
            Scale::Logit => (0.01, 0.99),
            Scale::SymLog => (-10.0, 10.0),
            Scale::Linear | Scale::Sqrt | Scale::DateTime | Scale::Custom => (0.0, 1.0),
        }
    }

    /// `true` for logarithmic scales.
    pub fn is_log(self) -> bool {
        matches!(self, Scale::Log10 | Scale::Ln | Scale::Log2)
    }

    /// Base of a logarithmic scale.
    pub fn log_base(self) -> Option<f64> {
        match self {
            Scale::Log10 => Some(10.0),
            Scale::Ln => Some(std::f64::consts::E),
            Scale::Log2 => Some(2.0),
            _ => None,
        }
    }
}

const LN_10: f64 = std::f64::consts::LN_10;

fn threshold(c: f64) -> f64 {
    if c.is_finite() && c > 0.0 { c } else { 1.0 }
}

/// Complementary error function erfc(x), accurate to about 1e-15 relative.
fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x < 0.0 {
        return 2.0 - erfc(-x);
    }
    if x < 2.5 {
        // erf(x) = 2/√π · e^(−x²) · Σ (2x²)ⁿ x / (1·3·…·(2n+1)); all terms positive.
        let (mut term, mut sum, mut n) = (x, x, 0.0);
        while term > sum * 1e-17 {
            n += 1.0;
            term *= 2.0 * x * x / (2.0 * n + 1.0);
            sum += term;
        }
        1.0 - 2.0 / std::f64::consts::PI.sqrt() * (-x * x).exp() * sum
    } else {
        // Continued fraction erfc(x) = e^(−x²)/√π · 1/(x + ½/(x + 1/(x + 3⁄2/(x + …)))).
        let mut f = x;
        for n in (1..=120).rev() {
            f = x + f64::from(n) / 2.0 / f;
        }
        (-x * x).exp() / (std::f64::consts::PI.sqrt() * f)
    }
}

/// Cumulative distribution function of the standard normal distribution.
pub fn normal_cdf(x: f64) -> f64 {
    0.5 * erfc(-x / std::f64::consts::SQRT_2)
}

/// Quantile function (inverse CDF) of the standard normal distribution; NaN outside 0 < p < 1.
///
/// Acklam's rational approximation refined by one Halley step (relative error ≈ 1e-15).
pub fn normal_quantile(p: f64) -> f64 {
    if !(p > 0.0 && p < 1.0) {
        return f64::NAN;
    }
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let tail = |q: f64| {
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    let x = if p < 0.02425 {
        tail((-2.0 * p.ln()).sqrt())
    } else if p > 1.0 - 0.02425 {
        -tail((-2.0 * (1.0 - p).ln()).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };
    let e = normal_cdf(x) - p;
    let u = e * (2.0 * std::f64::consts::PI).sqrt() * (x * x / 2.0).exp();
    x - u / (1.0 + x * u / 2.0)
}

/// Which way tick marks point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TickDirection {
    /// Into the plot area.
    In,
    /// Away from the plot area.
    #[default]
    Out,
    /// Across the axis line.
    Both,
}

choice_enum!(TickDirection {
    In => ("in", "In"),
    Out => ("out", "Out"),
    Both => ("both", "In and out"),
});

/// Tick mark style (used for major and minor ticks).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ticks {
    /// Draw tick marks.
    pub visible: bool,
    /// Direction.
    pub direction: TickDirection,
    /// Length in points.
    pub length: f64,
    /// Line width in points.
    pub width: f64,
    /// Colour.
    pub color: Color,
}

impl Ticks {
    /// Default major ticks.
    pub fn major() -> Self {
        Self {
            visible: true,
            direction: TickDirection::Out,
            length: 4.0,
            width: 1.0,
            color: Color::BLACK,
        }
    }

    /// Default minor ticks.
    pub fn minor() -> Self {
        Self {
            length: 2.0,
            width: 0.75,
            ..Self::major()
        }
    }
}

impl Default for Ticks {
    fn default() -> Self {
        Self::major()
    }
}

inspectable!(Ticks, "Tick marks", "Short lines marking values along an axis.", {
    essentials ["../major_increment" => "Step", "../minor_count" => "Minor per step", "../tick_values" => "Ticks at", "visible", "direction", "length", "color"]
    props {
        visible: "Show", "Draw these tick marks.", section = Appearance;
        direction: "Direction", "Whether ticks point into the plot, away from it, or both.", section = Appearance;
        length: "Length", "Tick length in points.", kind = PropKind::pt(0.0, 30.0), section = Appearance;
        width: "Width", "Tick line width in points.", kind = PropKind::pt(0.0, 10.0), section = Appearance;
        color: "Colour", "Tick colour.", section = Appearance;
    }
    children {}
    lists {}
});

/// Number format of tick labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NumberFormat {
    /// Decimal for moderate values, scientific for very large or small ones.
    #[default]
    Auto,
    /// Always decimal (1500, 0.002).
    Decimal,
    /// Mantissa × 10ⁿ.
    Scientific,
    /// Like scientific with exponents that are multiples of 3.
    Engineering,
    /// SI prefixes (1.5k, 2M, 3µ).
    SiPrefix,
}

choice_enum!(NumberFormat {
    Auto => ("auto", "Automatic"),
    Decimal => ("decimal", "Decimal"),
    Scientific => ("scientific", "Scientific (×10ⁿ)"),
    Engineering => ("engineering", "Engineering (×10³ⁿ)"),
    SiPrefix => ("si", "SI prefix (k, M, µ)"),
});

/// Tick label style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TickLabels {
    /// Show labels.
    pub visible: bool,
    /// Number format.
    pub format: NumberFormat,
    /// Fixed number of decimals (`None` = automatic).
    pub decimals: Option<f64>,
    /// Text before each label.
    pub prefix: String,
    /// Text after each label.
    pub suffix: String,
    /// Rotation in degrees.
    pub rotation: f64,
    /// Distance from the axis line (after ticks) in points.
    pub offset: f64,
    /// Font.
    pub font: Font,
    /// Tick-label table: extra rows of worksheet values written under (bottom/top axes) or
    /// beside (left/right axes) the tick labels.
    pub table: Vec<TickTableRow>,
}

impl Default for TickLabels {
    fn default() -> Self {
        Self {
            visible: true,
            format: NumberFormat::Auto,
            decimals: None,
            prefix: String::new(),
            suffix: String::new(),
            rotation: 0.0,
            offset: 2.0,
            font: Font::sized(9.0),
            table: Vec::new(),
        }
    }
}

/// One row of a tick-label table: the value of a worksheet column at each major tick.
///
/// The row of the column shown at a tick is the row of the plotted point nearest to the tick
/// (on category axes: the first row of that category), taken from the first plot of the
/// layer that reads workbook `book` (or the first plot if none does).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TickTableRow {
    /// Show this row.
    pub visible: bool,
    /// Workbook of the column.
    pub book: String,
    /// Column (short name).
    pub column: String,
    /// Row title written before the row (empty = none).
    pub title: String,
    /// Significant digits of numeric values.
    pub digits: i64,
    /// Font.
    pub font: Font,
}

impl Default for TickTableRow {
    fn default() -> Self {
        Self {
            visible: true,
            book: String::new(),
            column: String::new(),
            title: String::new(),
            digits: 4,
            font: Font::sized(9.0),
        }
    }
}

impl TickTableRow {
    /// A row showing `column` of workbook `book`, titled `title`.
    pub fn new(book: &str, column: &str, title: &str) -> Self {
        Self {
            book: book.into(),
            column: column.into(),
            title: title.into(),
            ..Self::default()
        }
    }
}

inspectable!(TickTableRow, "Table row", "Displays the value of a worksheet column at every major tick.", {
    display = |r| if r.title.is_empty() { format!("Row: {}", r.column) } else { format!("Row: {}", r.title) };
    essentials ["visible", "book", "column", "title"]
    props {
        visible: "Show", "Write this row.", section = Appearance;
        book: "Workbook", "Workbook (sheet) that holds the column whose values this row writes.", section = Appearance;
        column: "Column", "Column whose values are written. At each tick the row of the nearest plotted point is used.", section = Data;
        title: "Row title", "Text written before the row, e.g. the quantity. Empty: no title.", section = Appearance;
        digits: "Digits", "Significant digits of the numbers in this row (1–15); text cells are written as they are.", kind = PropKind::Int { min: 1, max: 15 }, section = Appearance;
    }
    children { font => "font" }
    lists {}
});

inspectable!(TickLabels, "Tick labels", "Numbers written next to the major ticks.", {
    essentials ["../major_increment" => "Step", "../tick_values" => "Ticks at", "visible", "format", "decimals", "rotation", "font/size"]
    props {
        visible: "Show", "Write values next to the major ticks.", section = Appearance;
        format: "Format", "Number format of the labels: automatic, decimal, scientific (×10ⁿ), engineering (×10³ⁿ) or SI prefix (k, M, µ). Automatic switches to scientific for very large or small values.", group = "Format", section = Appearance;
        decimals: "Decimals", "Fixed number of decimal places of every label. Auto: as many as the tick spacing needs.",
            kind = PropKind::OptFloat { min: 0.0, max: 15.0, step: 1.0, unit: "" }, group = "Format", section = Appearance;
        prefix: "Prefix", "Text written before each label.", group = "Format", section = Advanced;
        suffix: "Suffix", "Text written after each label, e.g. a unit.", group = "Format", section = Advanced;
        rotation: "Rotation", "Rotate labels, e.g. 45° for long labels.", kind = PropKind::DEGREES, group = "Position", section = Layout;
        offset: "Offset", "Gap between the ticks and the labels in points.", kind = PropKind::pt(0.0, 50.0), group = "Position", section = Layout;
    }
    children { font => "font" }
    lists { table => "row" }
});

/// Axis title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisTitle {
    /// Show the title.
    pub visible: bool,
    /// Title text (rich text markup, e.g. `Voltage (mV)` or `t^{2}`).
    pub text: String,
    /// Distance from the tick labels in points.
    pub offset: f64,
    /// Font.
    pub font: Font,
    /// Whether [`AxisTitle::text`] was set by hand (`Some(true)`) or follows the long name
    /// and unit of the plotted columns (`Some(false)`). `None` (new titles, projects saved
    /// before): an empty text or one equal to the generated title follows the columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_hand: Option<bool>,
}

impl Default for AxisTitle {
    fn default() -> Self {
        Self {
            visible: true,
            text: String::new(),
            offset: 4.0,
            font: Font::sized(10.0),
            by_hand: None,
        }
    }
}

impl AxisTitle {
    /// Whether to generate the title from the data. Legacy titles without a flag are
    /// automatic if empty or equal to the generated title.
    pub fn follows_columns(&self, generated: &str) -> bool {
        self.by_hand.map_or_else(
            || self.text.is_empty() || self.text == generated,
            |by_hand| !by_hand,
        )
    }

    /// Whether the title is automatic without inferring a match to a legacy stored title.
    pub(crate) fn follows_data(&self) -> bool {
        self.by_hand
            .map_or(self.text.is_empty(), |by_hand| !by_hand)
    }

    fn set_follows_data(&mut self, follows: bool) {
        if follows && !self.follows_data() {
            self.text.clear();
        }
        self.by_hand = Some(!follows);
    }

    fn set_text(&mut self, text: String) {
        self.text = text;
        self.by_hand = Some(true);
    }
}

inspectable!(AxisTitle, "Axis title", "Name of the quantity on an axis.", {
    essentials ["text", "visible", "font/size", "font/color", "font/bold", "font/italic", "follow_data"]
    props {
        visible: "Show", "Show the axis title.", section = Appearance;
        text: "Text", "Title text. Supports x^{2}, x_{i}, \\alpha and **bold** (switch off with LaTeX / markup in the font). Editing the text switches off Follow the data.", set = AxisTitle::set_text, section = Appearance;
        follow_data: "Follow the data", "Generate the title from the long name and unit of the plotted columns.", kind = PropKind::Bool, get = AxisTitle::follows_data, set = AxisTitle::set_follows_data, section = Appearance;
        offset: "Offset", "Gap between the tick labels and the title in points.", kind = PropKind::pt(0.0, 50.0), section = Layout;
    }
    children { font => "font" }
    lists {}
});

/// Major and minor grid lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grid {
    /// Lines at major ticks.
    pub major: LineStyle,
    /// Lines at minor ticks.
    pub minor: LineStyle,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            major: LineStyle::hidden(Color::rgb(0xc8, 0xc8, 0xc8), 0.5, Dash::Solid),
            minor: LineStyle::hidden(Color::rgb(0xe4, 0xe4, 0xe4), 0.5, Dash::Dot),
        }
    }
}

inspectable!(Grid, "Grid", "Lines across the plot area at tick positions.", {
    essentials ["major/visible" => "Major grid", "major/color" => "Major colour", "minor/visible" => "Minor grid", "minor/color" => "Minor colour"]
    props {}
    children { major => "major", minor => "minor" }
    lists {}
});

/// Marks drawn on the axis line at a break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BreakMarks {
    /// Two short slanted lines, one at each edge of the gap.
    #[default]
    Slashes,
    /// A zigzag across the gap.
    Zigzag,
    /// Only the gap.
    None,
}

choice_enum!(BreakMarks {
    Slashes => ("slashes", "Slanted lines //"),
    Zigzag => ("zigzag", "Zigzag"),
    None => ("none", "None (gap only)"),
});

/// An axis break: the values from `from` to `to` are left out, and the axis jumps over them
/// with a small gap.
///
/// The parts of the axis on both sides of a break are scaled independently: the gap sits at
/// [`AxisBreak::position`], so everything below the break fills the axis up to there and
/// everything above it fills the rest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisBreak {
    /// Use this break.
    pub visible: bool,
    /// Start of the left-out range in data units.
    pub from: f64,
    /// End of the left-out range in data units.
    pub to: f64,
    /// Where the gap is drawn, in percent of the axis length from the start of the range.
    pub position: f64,
    /// Width of the gap in points.
    pub gap: f64,
    /// Marks on the axis line.
    pub marks: BreakMarks,
    /// Size of the marks in points.
    pub mark_size: f64,
}

impl Default for AxisBreak {
    fn default() -> Self {
        Self {
            visible: true,
            from: 0.0,
            to: 0.0,
            position: 50.0,
            gap: 6.0,
            marks: BreakMarks::Slashes,
            mark_size: 8.0,
        }
    }
}

impl AxisBreak {
    /// A break leaving out `from..to`, drawn at `position` percent of the axis length.
    pub fn new(from: f64, to: f64, position: f64) -> Self {
        Self {
            from,
            to,
            position,
            ..Self::default()
        }
    }
}

inspectable!(AxisBreak, "Axis break", "Leaves out a range of values: the axis jumps over it with a small gap, e.g. to show a few large outliers without squeezing the rest of the data.", {
    display = |b| format!("Break {} … {}", b.from, b.to);
    essentials ["visible", "from", "to", "gap"]
    props {
        visible: "Use", "Leave out this range. Off: the axis runs through it.", section = Appearance;
        from: "From", "Start of the left-out range in data units.",
            kind = PropKind::Float { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 0.1, unit: "" }, section = Appearance;
        to: "To", "End of the left-out range in data units.",
            kind = PropKind::Float { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 0.1, unit: "" }, section = Appearance;
        position: "Position", "Where the gap is drawn, in percent of the axis length from the start of the range. The values below the break fill the axis up to here.",
            kind = PropKind::percent(1.0, 99.0), section = Layout;
        gap: "Gap", "Width of the gap in points.", kind = PropKind::pt(0.0, 50.0), section = Appearance;
        marks: "Marks", "Marks on the axis line at the gap: slanted lines or a zigzag.", group = "Marks", section = Appearance;
        mark_size: "Mark size", "Size of the break marks in points.", kind = PropKind::pt(0.0, 30.0), group = "Marks", section = Appearance;
    }
    children {}
    lists {}
});

/// What the tick labels of a horizontal axis show (X-ray diffraction, PK-07): the axis value
/// itself, or the lattice spacing d or the scattering vector q computed from it as a
/// scattering angle 2θ in degrees with [`Axis::wavelength`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowAs {
    /// The axis value (e.g. 2θ).
    #[default]
    Value,
    /// The d-spacing `λ / (2 sin θ)` in Å.
    DSpacing,
    /// The scattering vector `4π sin θ / λ` in Å⁻¹.
    Q,
}

choice_enum!(ShowAs {
    Value => ("value", "Axis value (2θ)"),
    DSpacing => ("d", "d-spacing (Å)"),
    Q => ("q", "q (Å⁻¹)"),
});

impl ShowAs {
    /// The shown quantity at the scattering angle `two_theta` (degrees) for the wavelength
    /// `lambda` (Å); NaN where it is undefined (2θ outside (0°, 180°]).
    pub fn value_at(self, two_theta: f64, lambda: f64) -> f64 {
        let s = (two_theta.to_radians() / 2.0).sin();
        let ok = two_theta > 0.0 && two_theta <= 180.0 && lambda > 0.0;
        match self {
            ShowAs::Value => two_theta,
            _ if !ok => f64::NAN,
            ShowAs::DSpacing => lambda / (2.0 * s),
            ShowAs::Q => 4.0 * std::f64::consts::PI * s / lambda,
        }
    }

    /// The scattering angle 2θ (degrees) where the shown quantity is `v`, the inverse of
    /// [`value_at`](Self::value_at); NaN if it cannot be reached.
    pub fn two_theta_at(self, v: f64, lambda: f64) -> f64 {
        let s = match self {
            ShowAs::Value => return v,
            ShowAs::DSpacing => lambda / (2.0 * v),
            ShowAs::Q => v * lambda / (4.0 * std::f64::consts::PI),
        };
        if s > 0.0 && s <= 1.0 && lambda > 0.0 {
            2.0 * s.asin().to_degrees()
        } else {
            f64::NAN
        }
    }

    /// Axis title of the shown quantity: (name, unit); `None` for [`ShowAs::Value`].
    pub fn title(self) -> Option<(&'static str, &'static str)> {
        match self {
            ShowAs::Value => None,
            ShowAs::DSpacing => Some(("d", "Å")),
            ShowAs::Q => Some(("q", "Å⁻¹")),
        }
    }
}

/// Ticks of an axis whose labels show d or q ([`Axis::show_as`]) over the range `lo..hi`
/// of 2θ: round values of the shown quantity (about `target` intervals, `minor_count` minor
/// ticks between them), placed at their 2θ positions. Returns the positions (2θ) and the
/// ticks in the shown quantity, whose major values are the labels; `None` if the axis
/// shows its own value or the range holds no valid 2θ.
pub fn derived_ticks(
    axis: &Axis,
    lo: f64,
    hi: f64,
    target: usize,
    minor_count: usize,
) -> Option<(crate::ticks::TickSet, crate::ticks::TickSet)> {
    if axis.show_as == ShowAs::Value || axis.wavelength.is_nan() || axis.wavelength <= 0.0 {
        return None;
    }
    let (lo, hi) = (lo.min(hi).max(1e-6), hi.max(lo).min(180.0));
    if lo >= hi {
        return None;
    }
    let (a, b) = (
        axis.show_as.value_at(lo, axis.wavelength),
        axis.show_as.value_at(hi, axis.wavelength),
    );
    if !(a.is_finite() && b.is_finite()) || a == b {
        return None;
    }
    // User positions are in the data's 2θ units even when the labels show d or q.
    let positions =
        crate::ticks::explicit_ticks(&axis.tick_values, lo, hi, minor_count).or_else(|| {
            axis.tick_anchor.filter(|v| v.is_finite()).map(|anchor| {
                crate::ticks::anchored_ticks(
                    lo,
                    hi,
                    axis.major_increment,
                    anchor,
                    minor_count,
                    target,
                )
            })
        });
    if let Some(positions) = positions {
        let mut major: Vec<_> = positions
            .major
            .iter()
            .map(|&v| axis.show_as.value_at(v, axis.wavelength))
            .collect();
        major.sort_by(f64::total_cmp);
        let shown = crate::ticks::TickSet {
            step: crate::ticks::min_spacing(&major),
            major,
            minor: Vec::new(),
        };
        return Some((positions, shown));
    }
    let shown = crate::ticks::compute_ticks(Scale::Linear, a, b, None, minor_count, target);
    let at = |v: &[f64]| -> Vec<f64> {
        v.iter()
            .map(|&v| axis.show_as.two_theta_at(v, axis.wavelength))
            .collect()
    };
    let positions = crate::ticks::TickSet {
        major: at(&shown.major),
        minor: at(&shown.minor),
        step: (hi - lo) / target.max(1) as f64,
    };
    Some((positions, shown))
}

/// Which edge of the layer an axis sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AxisSide {
    /// Bottom (primary X).
    #[default]
    Bottom,
    /// Left (primary Y).
    Left,
    /// Top (secondary X).
    Top,
    /// Right (secondary Y).
    Right,
}

impl AxisSide {
    /// `true` for bottom and top axes.
    pub fn is_horizontal(self) -> bool {
        matches!(self, AxisSide::Bottom | AxisSide::Top)
    }

    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            AxisSide::Bottom => "Bottom",
            AxisSide::Left => "Left",
            AxisSide::Top => "Top",
            AxisSide::Right => "Right",
        }
    }
}

/// One axis of a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Axis {
    /// Edge the axis is drawn on (fixed per axis).
    pub side: AxisSide,
    /// Draw the axis.
    pub visible: bool,
    /// Scale type.
    pub scale: Scale,
    /// Half-width of the linear region around zero of a [`Scale::SymLog`] axis (`c` > 0).
    pub linear_threshold: f64,
    /// Lower end of the range (`None` = automatic). Larger than a set `max`: drawn reversed.
    pub min: Option<f64>,
    /// Upper end of the range (`None` = automatic).
    pub max: Option<f64>,
    /// Draw the range from high to low.
    pub reverse: bool,
    /// Padding added around the data for automatic ranges, in percent of the span.
    pub margin: f64,
    /// Distance between major ticks (`None` = automatic).
    pub major_increment: Option<f64>,
    /// Reference position for evenly spaced major ticks, in data units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_anchor: Option<f64>,
    /// Explicit major tick positions in data units, separated by commas or whitespace.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tick_values: String,
    /// Number of minor ticks between two major ticks.
    pub minor_count: i64,
    /// Use this spacing when the axis is on the opposite edge. Older files always
    /// mirrored the primary axis, even if they stored a different step on this edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_tick_spacing: bool,
    /// Axis line.
    pub line: LineStyle,
    /// Major tick marks.
    pub major_ticks: Ticks,
    /// Minor tick marks.
    pub minor_ticks: Ticks,
    /// Tick labels.
    pub labels: TickLabels,
    /// Axis title.
    pub title: AxisTitle,
    /// Grid lines.
    pub grid: Grid,
    /// Distance of the axis line from the plot area edge, outwards, in points (for several Y
    /// axes side by side).
    pub offset: f64,
    /// Axis breaks (left-out ranges).
    pub breaks: Vec<AxisBreak>,
    /// Forward formula of a [`Scale::Custom`] axis in `x`, e.g. `x^2`.
    pub custom_forward: String,
    /// Inverse of [`Axis::custom_forward`], e.g. `sqrt(x)`.
    pub custom_inverse: String,
    /// Draw line, ticks, tick labels and title in the colour of the first plot of the layer
    /// whose data uses this axis (as in double-Y graphs, to tell the Y axes apart).
    pub color_from_plot: bool,
    /// Unit the axis is shown in, e.g. `ms` for a column in `s` (empty = the column's unit).
    /// Scales the tick labels and the unit in the title; the data stay unchanged.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub display_unit: String,
    /// What the tick labels of a horizontal axis show: its value (2θ), or the d-spacing or
    /// q computed from it with [`Axis::wavelength`] (X-ray diffraction).
    #[serde(skip_serializing_if = "is_value")]
    pub show_as: ShowAs,
    /// Wavelength in Å for [`Axis::show_as`] d or q (default Cu Kα1).
    #[serde(skip_serializing_if = "is_cu_ka1")]
    pub wavelength: f64,
}

/// Cu Kα1 wavelength in Å, the default of [`Axis::wavelength`].
pub const CU_KA1: f64 = 1.540593;

fn is_value(s: &ShowAs) -> bool {
    *s == ShowAs::Value
}

fn is_cu_ka1(v: &f64) -> bool {
    *v == CU_KA1
}

impl Axis {
    /// A primary axis (bottom or left) with labels and title.
    pub fn primary(side: AxisSide) -> Self {
        Self {
            side,
            visible: true,
            scale: Scale::Linear,
            linear_threshold: 1.0,
            min: None,
            max: None,
            reverse: false,
            margin: 4.0,
            major_increment: None,
            tick_anchor: None,
            tick_values: String::new(),
            minor_count: 1,
            own_tick_spacing: false,
            line: LineStyle::solid(Color::BLACK, 1.0),
            major_ticks: Ticks::major(),
            minor_ticks: Ticks::minor(),
            labels: TickLabels::default(),
            title: AxisTitle::default(),
            grid: Grid::default(),
            offset: 0.0,
            breaks: Vec::new(),
            custom_forward: String::new(),
            custom_inverse: String::new(),
            color_from_plot: false,
            display_unit: String::new(),
            show_as: ShowAs::Value,
            wavelength: CU_KA1,
        }
    }

    /// A secondary axis (top or right) that only closes the frame: line, inward ticks, no labels.
    pub fn frame(side: AxisSide) -> Self {
        let mut a = Self::primary(side);
        a.major_ticks.direction = TickDirection::In;
        a.minor_ticks.direction = TickDirection::In;
        a.labels.visible = false;
        a.title.visible = false;
        a
    }

    /// `true` if both ends of the range are fixed.
    pub fn has_fixed_range(&self) -> bool {
        self.min.is_some() && self.max.is_some()
    }

    fn set_tick_spacing(&mut self, step: Option<f64>, minor: i64) {
        if self.major_increment != step || self.minor_count != minor {
            self.major_increment = step;
            self.minor_count = minor;
            self.own_tick_spacing = step.is_some() || minor != 1;
        }
    }

    /// The compiled formulas of a [`Scale::Custom`] axis: `None` for other scales, an error
    /// message if the formulas are invalid (the axis is then drawn linear).
    pub fn custom_scale(&self) -> Option<Result<crate::CustomScale, String>> {
        (self.scale == Scale::Custom)
            .then(|| crate::CustomScale::new(&self.custom_forward, &self.custom_inverse))
    }
}

impl Default for Axis {
    fn default() -> Self {
        Self::primary(AxisSide::Bottom)
    }
}

inspectable!(Axis, "Axis", "Scale, range, ticks, labels and title along one edge of a layer.", {
    display = |a| format!("{} axis", a.side.name());
    essentials ["min", "max", "scale", "major_increment", "minor_count", "title/text" => "Title", "display_unit"]
    props {
        visible: "Show", "Draw this axis.", section = Appearance;
        scale: "Scale", "How values map to positions (linear, log, date/time…). Options: linear, logarithmic, reciprocal, probability (%), logit, symmetric log, square root, date/time or a custom formula. Linear axes of date/time columns show dates automatically.", group = "Scale", section = Data;
        custom_forward: "Formula", "Custom formula scale: position as a function of the value x, e.g. x^2. Needs the inverse too; invalid formulas draw a linear axis.", group = "Scale", section = Advanced;
        custom_inverse: "Inverse formula", "Custom formula scale: the value x as a function of the position, e.g. sqrt(x) for x^2. Ticks are placed through it.", group = "Scale", section = Advanced;
        linear_threshold: "Linear threshold", "Symmetric log only: the axis is linear between −c and c and logarithmic outside.",
            kind = PropKind::Float { min: 1e-12, max: f64::INFINITY, step: 0.1, unit: "" }, group = "Scale", section = Advanced;
        min: "From", "Lower end of the axis range. Auto fits the data. From larger than To draws the axis reversed.", group = "Scale", section = Data;
        max: "To", "Upper end of the axis range. Auto fits the data. To smaller than From draws the axis reversed.", group = "Scale", section = Data;
        reverse: "Reverse", "Draw the range from high to low.", group = "Scale", section = Data;
        display_unit: "Display unit", "Shows the axis in another unit of the same quantity: ms, min or h for a column in s, µV, mV or kV for one in volts. Any metric prefix of the column's Units works, without a formula column. Scales the tick labels and the unit in the title; the worksheet values stay unchanged. Empty: the column's unit.", group = "Scale", section = Data;
        show_as: "Show as", "Label the ticks of a 2θ axis with 2θ, the d-spacing λ / (2 sin θ) in Å or q = 4π sin θ / λ in Å⁻¹. For bottom and top axes of a diffraction scan, with the wavelength below. The ticks fall on round values of d or q and follow zoom and pan.", group = "Scale", section = Advanced;
        wavelength: "Wavelength", "X-ray wavelength in Å for Show as d or q (Cu Kα1 = 1.540593 Å).",
            kind = PropKind::Float { min: 0.01, max: 100.0, step: 0.0001, unit: "Å" }, group = "Scale", section = Advanced;
        offset: "Offset", "Moves the axis away from the plot area, outwards. Use it to place several Y axes side by side.",
            kind = PropKind::pt(0.0, 300.0), section = Layout;
        color_from_plot: "Colour from plot", "Colour the axis like the first plot on it. Draws the axis line, ticks, labels and title in that colour, so the Y axes of a double-Y graph can be told apart.", section = Appearance;
        margin: "Auto margin", "Padding around the data when the range is automatic.",
            kind = PropKind::percent(0.0, 50.0), group = "Scale", section = Advanced;
        major_increment: "Major step", "Distance between major ticks. Auto chooses 1, 2 or 5 × 10ⁿ.",
            kind = PropKind::OptFloat { min: 0.0, max: f64::INFINITY, step: 0.1, unit: "" }, group = "Tick values", set = |a: &mut Axis, step| a.set_tick_spacing(step, a.minor_count), section = Data;
        minor_count: "Minor ticks per step", "Number of minor ticks between two major ticks.",
            kind = PropKind::Int { min: 0, max: 20 }, group = "Tick values", set = |a: &mut Axis, minor| a.set_tick_spacing(a.major_increment, minor), section = Data;
        tick_anchor: "First tick", "On linear and square-root scales, place major ticks at this value and whole steps on either side. Auto uses multiples of the step.", group = "Tick values", section = Data;
        tick_values: "Ticks at", "Major tick positions in data units, separated by spaces or commas. A list overrides the step and first tick. Invalid entries are skipped.", group = "Tick values", section = Data;
    }
    children {
        line => "line",
        major_ticks => "major_ticks",
        minor_ticks => "minor_ticks",
        labels => "labels",
        title => "title",
        grid => "grid",
    }
    lists { breaks => "break" }
});

/// The four axes of a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Axes {
    /// Bottom axis (primary X).
    pub bottom: Axis,
    /// Left axis (primary Y).
    pub left: Axis,
    /// Top axis.
    pub top: Axis,
    /// Right axis.
    pub right: Axis,
}

impl Default for Axes {
    fn default() -> Self {
        Self {
            bottom: Axis::primary(AxisSide::Bottom),
            left: Axis::primary(AxisSide::Left),
            top: Axis::frame(AxisSide::Top),
            right: Axis::frame(AxisSide::Right),
        }
    }
}

impl Axes {
    /// All four axes.
    pub fn all(&self) -> [&Axis; 4] {
        [&self.bottom, &self.left, &self.top, &self.right]
    }

    /// The axis on a side.
    pub fn get(&self, side: AxisSide) -> &Axis {
        match side {
            AxisSide::Bottom => &self.bottom,
            AxisSide::Left => &self.left,
            AxisSide::Top => &self.top,
            AxisSide::Right => &self.right,
        }
    }

    /// The axis on a side, mutably.
    pub fn get_mut(&mut self, side: AxisSide) -> &mut Axis {
        match side {
            AxisSide::Bottom => &mut self.bottom,
            AxisSide::Left => &mut self.left,
            AxisSide::Top => &mut self.top,
            AxisSide::Right => &mut self.right,
        }
    }

    /// Path segment of the axis on a side (relative to [`Axes`]).
    pub fn segment(side: AxisSide) -> &'static str {
        match side {
            AxisSide::Bottom => "bottom",
            AxisSide::Left => "left",
            AxisSide::Top => "top",
            AxisSide::Right => "right",
        }
    }
}

inspectable!(Axes, "Axes", "The four axes framing a layer.", {
    essentials ["bottom/visible" => "Bottom axis", "left/visible" => "Left axis", "top/visible" => "Top axis", "right/visible" => "Right axis"]
    props {}
    children { bottom => "bottom", left => "left", top => "top", right => "right" }
    lists {}
});

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    #[test]
    fn normal_distribution_reference_values() {
        // Reference values from tables (R: qnorm, pnorm; erfc via scipy).
        assert!(close(erfc(1.0), 0.157_299_207_050_285_13, 1e-14));
        assert!(close(erfc(3.0), 2.209_049_699_858_544e-5, 1e-12));
        assert!(close(erfc(-0.5), 1.520_499_877_813_046_5, 1e-14));
        assert!(close(normal_cdf(1.96), 0.975_002_104_851_780, 1e-13));
        assert!(close(normal_quantile(0.975), 1.959_963_984_540_054, 1e-12));
        assert!(close(
            normal_quantile(0.001),
            -3.090_232_306_167_813_5,
            1e-12
        ));
        assert!(close(normal_quantile(1e-9), -5.997_807_015_007_686, 1e-10));
        assert_eq!(normal_quantile(0.5), 0.0);
        assert!(normal_quantile(0.0).is_nan() && normal_quantile(1.0).is_nan());
    }

    #[test]
    fn forward_inverse_roundtrip() {
        let cases: &[(Scale, &[f64])] = &[
            (Scale::Linear, &[-3.0, 0.0, 2.5e9]),
            (Scale::Log10, &[1e-5, 1.0, 3e7]),
            (Scale::Ln, &[0.1, 2.0]),
            (Scale::Log2, &[0.25, 1024.0]),
            (Scale::Reciprocal, &[0.01, 1.0, 300.0]),
            (Scale::Probability, &[0.01, 1.0, 50.0, 97.5, 99.99]),
            (Scale::Logit, &[1e-4, 0.3, 0.5, 0.999]),
            (Scale::SymLog, &[-1e6, -0.5, 0.0, 0.3, 42.0]),
            (Scale::Sqrt, &[0.0, 2.0, 1e4]),
            (Scale::DateTime, &[1.7e9, -86400.0]),
        ];
        for (s, vals) in cases {
            for c in [1.0, 0.01, 10.0] {
                for &v in *vals {
                    let t = s.forward_with(v, c);
                    assert!(t.is_finite(), "{s:?} {v}");
                    let back = s.inverse_with(t, c);
                    assert!(close(back, v, 1e-11), "{s:?} c={c}: {v} → {t} → {back}");
                }
            }
        }
        assert_eq!(Scale::Probability.forward(50.0), 0.0);
        assert_eq!(Scale::Logit.forward(0.5), 0.0);
        assert!(close(Scale::SymLog.forward(9.0), 1.0, 1e-15));
        assert!(close(Scale::SymLog.forward_with(-99.9, 0.1), -3.0, 1e-14));
    }

    #[test]
    fn invalid_domains() {
        for (s, bad) in [
            (Scale::Reciprocal, [0.0, -1.0]),
            (Scale::Probability, [0.0, 100.0]),
            (Scale::Logit, [0.0, 1.0]),
            (Scale::Sqrt, [-1e-9, f64::NAN]),
            (Scale::SymLog, [f64::INFINITY, f64::NAN]),
        ] {
            for v in bad {
                assert!(!s.is_valid(v), "{s:?} {v}");
            }
            let (a, b) = s.default_range();
            assert!(s.is_valid(a) && s.is_valid(b) && a < b, "{s:?}");
        }
    }
}
