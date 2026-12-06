//! Settings of the statistical plot kinds (histogram, box, violin, strip, QQ, ECDF).

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::{LineStyle, Symbol, SymbolShape};

/// How the bins of a histogram are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BinRule {
    /// The narrower of Freedman–Diaconis and Sturges (numpy's `"auto"`).
    #[default]
    Auto,
    /// Width 2·IQR·n^(−1/3); robust against outliers.
    FreedmanDiaconis,
    /// log₂(n) + 1 bins; good for small, roughly normal samples.
    Sturges,
    /// Width 3.49·σ·n^(−1/3) (exactly (24√π/n)^(1/3)·σ).
    Scott,
    /// A fixed number of bins ([`StatStyle::bin_count`]).
    Count,
    /// A fixed bin width ([`StatStyle::bin_width`]).
    Width,
}

choice_enum!(BinRule {
    Auto => ("auto", "Automatic"),
    FreedmanDiaconis => ("fd", "Freedman–Diaconis"),
    Sturges => ("sturges", "Sturges"),
    Scott => ("scott", "Scott"),
    Count => ("count", "Number of bins"),
    Width => ("width", "Bin width"),
});

/// What the height of a histogram bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HistNorm {
    /// Number of values in the bin.
    #[default]
    Count,
    /// Fraction of all values in the bin (heights sum to 1).
    Probability,
    /// Probability density (the bar areas sum to 1).
    Density,
    /// Number of values up to the end of the bin.
    CumulativeCount,
    /// Fraction of values up to the end of the bin (ends at 1).
    CumulativeProbability,
}

choice_enum!(HistNorm {
    Count => ("count", "Count"),
    Probability => ("probability", "Probability"),
    Density => ("density", "Density"),
    CumulativeCount => ("cumulative_count", "Cumulative count"),
    CumulativeProbability => ("cumulative_probability", "Cumulative probability"),
});

impl HistNorm {
    /// Automatic Y axis title of a histogram with this normalisation.
    pub fn axis_title(self) -> &'static str {
        match self {
            HistNorm::Count => "Count",
            HistNorm::Probability => "Probability",
            HistNorm::Density => "Density",
            HistNorm::CumulativeCount => "Cumulative count",
            HistNorm::CumulativeProbability => "Cumulative probability",
        }
    }
}

/// A distribution curve drawn over a histogram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HistCurve {
    /// No curve.
    #[default]
    None,
    /// Normal distribution with the sample mean and standard deviation.
    Normal,
    /// Gaussian kernel density estimate.
    Kde,
}

choice_enum!(HistCurve {
    None => ("none", "None"),
    Normal => ("normal", "Normal distribution"),
    Kde => ("kde", "Kernel density"),
});

/// Where the whiskers of a box plot end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WhiskerRule {
    /// At the most extreme values within 1.5 IQR of the box (Tukey); values beyond are
    /// outliers.
    #[default]
    Tukey,
    /// At the smallest and largest value (no outliers).
    MinMax,
    /// At the 5th and 95th percentile.
    P5To95,
    /// At the 10th and 90th percentile.
    P10To90,
}

choice_enum!(WhiskerRule {
    Tukey => ("iqr", "1.5 IQR (Tukey)"),
    MinMax => ("min_max", "Min – max"),
    P5To95 => ("p5_95", "5th – 95th percentile"),
    P10To90 => ("p10_90", "10th – 90th percentile"),
});

/// Rule of thumb for the bandwidth of a kernel density estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BandwidthRule {
    /// Scott: σ·n^(−1/5) (scipy's default).
    #[default]
    Scott,
    /// Silverman: σ·(3n/4)^(−1/5).
    Silverman,
}

choice_enum!(BandwidthRule {
    Scott => ("scott", "Scott"),
    Silverman => ("silverman", "Silverman"),
});

/// What is drawn inside a violin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViolinInner {
    /// A slim box plot (box from the quartiles, whiskers, median dot).
    #[default]
    Box,
    /// Dashed lines at the quartiles, a solid line at the median.
    Quartiles,
    /// The data values as small points.
    Points,
    /// Nothing.
    None,
}

choice_enum!(ViolinInner {
    Box => ("box", "Box"),
    Quartiles => ("quartiles", "Quartile lines"),
    Points => ("points", "Points"),
    None => ("none", "None"),
});

/// Settings of the statistical plot kinds. Each plot kind uses its own group of settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatStyle {
    /// Histogram: how the bins are chosen.
    pub bins: BinRule,
    /// Histogram: number of bins for [`BinRule::Count`].
    pub bin_count: i64,
    /// Histogram: bin width for [`BinRule::Width`].
    pub bin_width: f64,
    /// Histogram: left edge of the first bin (`None` = automatic).
    pub bin_start: Option<f64>,
    /// Histogram: what the bar heights show.
    pub normalize: HistNorm,
    /// Histogram: distribution curve drawn over the bars.
    pub curve: HistCurve,
    /// Box: where the whiskers end.
    pub whiskers: WhiskerRule,
    /// Box: notches showing the 95 % confidence interval of the median.
    pub notch: bool,
    /// Box and violin: mark the mean.
    pub show_mean: bool,
    /// Box: draw the values beyond the whiskers with the plot's symbol.
    pub outliers: bool,
    /// Box, violin and strip: width in percent of the space of one group.
    pub box_width: f64,
    /// Violin and density curves: bandwidth rule.
    pub bandwidth: BandwidthRule,
    /// Violin and density curves: factor on the bandwidth (> 1 smoother, < 1 more detail).
    pub bandwidth_adjust: f64,
    /// Violin: what is drawn inside.
    pub inner: ViolinInner,
    /// Violin: end the outline at the smallest and largest value instead of letting the
    /// density run out.
    pub cut: bool,
    /// Ridgeline: height of the highest ridge in units of the spacing between ridges (above 1
    /// the ridges overlap).
    pub ridge_overlap: f64,
    /// Strip: random horizontal spread in percent of the group width.
    pub jitter: f64,
    /// Strip: seed of the jitter, so redrawing and exports give the same picture.
    pub seed: i64,
    /// QQ: line through the first and third quartiles.
    pub reference_line: bool,
    /// ECDF: draw steps (otherwise the points are connected).
    pub steps: bool,
    /// Density curve, QQ reference line and median line.
    pub overlay: LineStyle,
    /// Mean marker.
    pub mean_symbol: Symbol,
}

impl Default for StatStyle {
    fn default() -> Self {
        Self {
            bins: BinRule::Auto,
            bin_count: 10,
            bin_width: 1.0,
            bin_start: None,
            normalize: HistNorm::Count,
            curve: HistCurve::None,
            whiskers: WhiskerRule::Tukey,
            notch: false,
            show_mean: false,
            outliers: true,
            box_width: 60.0,
            bandwidth: BandwidthRule::Scott,
            bandwidth_adjust: 1.0,
            inner: ViolinInner::Box,
            cut: false,
            ridge_overlap: 1.5,
            jitter: 40.0,
            seed: 1,
            reference_line: true,
            steps: true,
            overlay: LineStyle::solid(Color::rgb(0x30, 0x30, 0x30), 1.5),
            mean_symbol: Symbol {
                shape: SymbolShape::Diamond,
                size: 6.0,
                fill: Color::WHITE,
                edge: Color::rgb(0x30, 0x30, 0x30),
                edge_width: 1.0,
                ..Symbol::default()
            },
        }
    }
}

inspectable!(StatStyle, "Statistics", "Settings of histograms, box, violin, ridgeline, strip, QQ and ECDF plots. Each plot type uses its own group.", {
    essentials ["bins", "bin_count", "whiskers", "bandwidth", "jitter"]
    props {
        bins: "Bins", "How the bins are chosen: automatically by a rule, by number or by width.", group = "Histogram", section = Appearance;
        bin_count: "Number of bins", "Number of bins when Bins is 'Number of bins'.", kind = PropKind::Int { min: 1, max: 10000 }, group = "Histogram", section = Appearance;
        bin_width: "Bin width", "Width of the bins in data units when Bins is 'Bin width'.",
            kind = PropKind::Float { min: 0.0, max: f64::INFINITY, step: 0.1, unit: "" }, group = "Histogram", section = Appearance;
        bin_start: "First bin at", "Left edge of the first bin. Auto (empty): at the smallest value (bin width: a multiple of the width).", group = "Histogram", section = Appearance;
        normalize: "Height", "What the bar heights show: counts, fractions, probability density or cumulative values.", group = "Histogram", section = Appearance;
        curve: "Curve", "Distribution curve over the bars, scaled to the bar heights.", group = "Histogram", section = Appearance;
        whiskers: "Whiskers", "Where the whiskers end. With 1.5 IQR, values further than 1.5 box heights from the box are outliers.", group = "Box", section = Layout;
        notch: "Notches", "Narrow the box around the median to its 95 % confidence interval (median ± 1.57·IQR/√n). Non-overlapping notches suggest different medians.", group = "Box", section = Layout;
        outliers: "Outliers", "Draw the values beyond the whiskers with the plot symbol.", group = "Box", section = Layout;
        show_mean: "Mean", "Mark the mean with the mean symbol (box and violin).", group = "Box", section = Layout;
        box_width: "Width", "Width of boxes, violins and strips in percent of the space of one group.", kind = PropKind::percent(1.0, 100.0), group = "Box", section = Layout;
        bandwidth: "Bandwidth", "Rule of thumb for the smoothing of violins, ridges and density curves.", group = "Violin", section = Appearance;
        bandwidth_adjust: "Bandwidth factor", "Factor on the bandwidth: above 1 smoother, below 1 more detail.",
            kind = PropKind::Float { min: 0.05, max: 20.0, step: 0.1, unit: "" }, group = "Violin", section = Appearance;
        inner: "Inside", "What is drawn inside each violin: a small box, the quartile lines, the points, or nothing.", group = "Violin", section = Appearance;
        cut: "Cut at data", "End the violins and ridges at the smallest and largest value instead of letting the density run out.", group = "Violin", section = Advanced;
        ridge_overlap: "Overlap", "Height of the highest ridge in ridge spacings: 1 just touches the ridge above, larger values overlap it. All ridges share one density scale.",
            kind = PropKind::Float { min: 0.1, max: 10.0, step: 0.1, unit: "" }, group = "Ridgeline", section = Appearance;
        jitter: "Jitter", "Random horizontal spread of the points in percent of the group width.", kind = PropKind::percent(0.0, 100.0), group = "Strip", section = Appearance;
        seed: "Seed", "Seed of the jitter. The same seed always gives the same picture.", kind = PropKind::Int { min: 0, max: 1_000_000 }, group = "Strip", section = Advanced;
        reference_line: "Reference line", "Line through the first and third quartiles; normal data lies close to it.", group = "QQ / ECDF", section = Appearance;
        steps: "Steps", "Draw the ECDF as steps; otherwise the points are connected.", group = "QQ / ECDF", section = Appearance;
    }
    children { overlay => "overlay", mean_symbol => "mean_symbol" }
    lists {}
});
