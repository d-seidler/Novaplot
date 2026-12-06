//! Extended statistical charts: Pareto charts, Bland–Altman plots, forest plots, raincloud
//! plots, marginal histograms of scatter plots and 2D kernel density estimates.
//!
//! [`ChartStyle`] holds their settings; the functions here compute what they show in data
//! units ([`pareto`], [`bland_altman`], [`kde2d`]), independent of drawing.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::stats;
use crate::style::{Dash, Font, LineStyle};

/// What a scatter plot shows in the small panels along its top and right edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarginalKind {
    /// No marginal panels.
    #[default]
    None,
    /// Histograms of X (top) and Y (right).
    Histogram,
    /// Kernel density curves of X (top) and Y (right).
    Density,
}

choice_enum!(MarginalKind {
    None => ("none", "None"),
    Histogram => ("histogram", "Histograms"),
    Density => ("density", "Density curves"),
});

/// Settings of Pareto, Bland–Altman, forest and raincloud plots, the marginal panels of
/// scatter plots and 2D kernel density plots. Bars, boxes, violins and squares use the plot's
/// fill and line, points its symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartStyle {
    /// Pareto: the cumulative-percent line.
    pub cumulative_line: LineStyle,
    /// Pareto: sort the bars by value, largest first.
    pub sort_descending: bool,
    /// Bland–Altman: difference in percent of the mean instead of absolute.
    pub percent_difference: bool,
    /// Bland–Altman: the limits of agreement lie this many standard deviations from the mean
    /// difference.
    pub agreement_z: f64,
    /// Bland–Altman: line at the mean difference.
    pub mean_line: LineStyle,
    /// Bland–Altman: lines at the limits of agreement.
    pub agreement_line: LineStyle,
    /// Bland–Altman: write the values next to the lines.
    pub line_labels: bool,
    /// Font of the Bland–Altman line labels and the Pareto percent axis.
    pub label_font: Font,
    /// Forest: ratio measure (odds or risk ratios): logarithmic X axis, no effect at 1
    /// instead of 0.
    pub ratio: bool,
    /// Forest: the last row is the pooled summary, drawn as a diamond.
    pub summary_row: bool,
    /// Forest: the vertical line of no effect.
    pub null_line: LineStyle,
    /// Raincloud: groups stacked vertically, values along X.
    pub horizontal: bool,
    /// Scatter plots: histograms or density curves along the top and right edges.
    pub marginal: MarginalKind,
    /// Height of the marginal panels in points.
    pub marginal_size: f64,
    /// Number of bins of the marginal histograms.
    pub marginal_bins: i64,
    /// 2D KDE: bandwidth factor (kernel covariance = factor² × data covariance); 0 = Scott's
    /// rule n^(−1/6).
    pub kde_factor: f64,
    /// 2D KDE: grid points along each axis.
    pub kde_grid: i64,
}

impl Default for ChartStyle {
    fn default() -> Self {
        let grey = Color::rgb(0x50, 0x50, 0x50);
        Self {
            cumulative_line: LineStyle::solid(Color::rgb(0xc0, 0x39, 0x2b), 1.5),
            sort_descending: true,
            percent_difference: false,
            agreement_z: 1.96,
            mean_line: LineStyle::solid(grey, 1.0),
            agreement_line: LineStyle {
                dash: Dash::Dash,
                ..LineStyle::solid(grey, 1.0)
            },
            line_labels: true,
            label_font: Font::sized(8.0),
            ratio: false,
            summary_row: false,
            null_line: LineStyle {
                dash: Dash::Dash,
                ..LineStyle::solid(grey, 0.75)
            },
            horizontal: false,
            marginal: MarginalKind::None,
            marginal_size: 50.0,
            marginal_bins: 20,
            kde_factor: 0.0,
            kde_grid: 60,
        }
    }
}

inspectable!(ChartStyle, "Charts", "Settings of Pareto charts, Bland–Altman plots, forest plots, raincloud plots, the marginal panels of scatter plots and 2D kernel density plots. Bars, boxes and violins use the plot's fill and line, points its symbol.", {
    essentials ["sort_descending", "agreement_z", "marginal", "kde_factor"]
    props {
        sort_descending: "Sort descending", "Pareto: sort the bars by value, largest first (the cumulative line then rises fastest at the left).", group = "Pareto", section = Appearance;
        percent_difference: "Percent difference", "Bland–Altman: plot the difference in percent of the mean of both methods, 100·(A − B)/mean, instead of A − B.", group = "Bland–Altman", section = Appearance;
        agreement_z: "Limits", "Bland–Altman: the limits of agreement lie this many standard deviations of the differences from the mean difference (1.96: 95 %).", kind = PropKind::Float { min: 0.0, max: 10.0, step: 0.01, unit: "SD" }, group = "Bland–Altman", section = Appearance;
        line_labels: "Line labels", "Bland–Altman: write the mean difference and the limits of agreement next to their lines.", group = "Bland–Altman", section = Appearance;
        ratio: "Ratio measure", "Forest: the estimates are ratios (odds, risk or hazard ratios): logarithmic X axis and the line of no effect at 1 instead of 0.", group = "Forest", section = Appearance;
        summary_row: "Summary row", "Forest: the last row is the pooled estimate, drawn as a diamond from its lower to its upper limit.", group = "Forest", section = Appearance;
        horizontal: "Horizontal", "Raincloud: groups stacked from top to bottom with the values along X, instead of side by side with the values along Y.", group = "Raincloud", section = Appearance;
        marginal: "Marginal panels", "Scatter and line + symbol plots: histograms or kernel density curves of X along the top and of Y along the right edge of the plot area.", group = "Marginal", section = Appearance;
        marginal_size: "Panel size", "Size of the marginal panels in points: the height of the top panel and the width of the right one.", kind = PropKind::pt(10.0, 200.0), group = "Marginal", section = Appearance;
        marginal_bins: "Panel bins", "Number of equal bins of the marginal histograms over the data range.", kind = PropKind::Int { min: 1, max: 500 }, group = "Marginal", section = Appearance;
        kde_factor: "Bandwidth factor", "2D KDE: the kernel covariance is this factor squared times the covariance of the data (as scipy's gaussian_kde). 0: Scott's rule, n^(−1/6).", kind = PropKind::Float { min: 0.0, max: 10.0, step: 0.05, unit: "" }, group = "2D KDE", section = Appearance;
        kde_grid: "Grid points", "2D KDE: number of grid points along each axis the density is computed on.", kind = PropKind::Int { min: 5, max: 400 }, group = "2D KDE", section = Appearance;
    }
    children { cumulative_line => "cumulative_line", mean_line => "mean_line", agreement_line => "agreement_line", label_font => "label_font", null_line => "null_line" }
    lists {}
});

/// The bars of a Pareto chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Pareto {
    /// Category names, in bar order.
    pub names: Vec<String>,
    /// Bar values (sums per category), in bar order.
    pub values: Vec<f64>,
    /// Cumulative percentage of the total after each bar (the last is 100).
    pub cumulative_percent: Vec<f64>,
}

impl Pareto {
    /// Sum of all bars.
    pub fn total(&self) -> f64 {
        self.values.iter().sum()
    }
}

/// Pareto chart of `values` by category `names` (paired by index): values of one category are
/// summed; missing names or values and negative values are left out. With `sort`, the bars are
/// ordered largest first (ties keep their order of first appearance).
pub fn pareto(names: &[String], values: &[f64], sort: bool) -> Pareto {
    let mut cats: Vec<(String, f64)> = Vec::new();
    for (n, &v) in names.iter().zip(values) {
        let n = n.trim();
        if n.is_empty() || !v.is_finite() || v < 0.0 {
            continue;
        }
        match cats.iter_mut().find(|c| c.0 == n) {
            Some(c) => c.1 += v,
            None => cats.push((n.to_owned(), v)),
        }
    }
    if sort {
        cats.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    let total: f64 = cats.iter().map(|c| c.1).sum();
    let mut sum = 0.0;
    let cumulative_percent = cats
        .iter()
        .map(|c| {
            sum += c.1;
            if total > 0.0 {
                100.0 * sum / total
            } else {
                0.0
            }
        })
        .collect();
    let (names, values) = cats.into_iter().unzip();
    Pareto {
        names,
        values,
        cumulative_percent,
    }
}

/// A Bland–Altman comparison of two measurement methods.
#[derive(Debug, Clone, PartialEq)]
pub struct BlandAltman {
    /// (mean of both methods, difference) per complete pair.
    pub points: Vec<(f64, f64)>,
    /// Mean of the differences (the bias).
    pub mean_difference: f64,
    /// Sample standard deviation (n − 1) of the differences.
    pub sd: f64,
}

impl BlandAltman {
    /// Lower and upper limit of agreement: mean difference ∓ `z` standard deviations.
    pub fn limits(&self, z: f64) -> (f64, f64) {
        (
            self.mean_difference - z * self.sd,
            self.mean_difference + z * self.sd,
        )
    }
}

/// Bland–Altman analysis of methods `a` and `b` (paired by index; pairs with a missing value
/// are left out): X = (a + b)/2, Y = a − b, or with `percent` 100·(a − b)/mean (pairs with a
/// zero mean are then left out). `None` without pairs.
pub fn bland_altman(a: &[f64], b: &[f64], percent: bool) -> Option<BlandAltman> {
    let points: Vec<(f64, f64)> = a
        .iter()
        .zip(b)
        .filter_map(|(&a, &b)| {
            let m = (a + b) / 2.0;
            let d = if percent { 100.0 * (a - b) / m } else { a - b };
            (m.is_finite() && d.is_finite()).then_some((m, d))
        })
        .collect();
    if points.is_empty() {
        return None;
    }
    let diffs: Vec<f64> = points.iter().map(|p| p.1).collect();
    let sd = if diffs.len() > 1 {
        stats::std_dev(&diffs, 1)
    } else {
        0.0
    };
    Some(BlandAltman {
        mean_difference: stats::mean(&diffs),
        sd,
        points,
    })
}

/// A Gaussian kernel density estimate of X/Y pairs, as `scipy.stats.gaussian_kde`.
///
/// scipy's convention: the kernel covariance is `factor²` times the sample covariance of the
/// data (normalised by n − 1), and the density at p is
/// `1/n · Σ exp(−½ (p − pᵢ)ᵀ Σ⁻¹ (p − pᵢ)) / (2π √det Σ)`. Scott's factor in d dimensions is
/// n^(−1/(d+4)), n^(−1/6) for d = 2.
#[derive(Debug, Clone, PartialEq)]
pub struct Kde2d {
    pts: Vec<(f64, f64)>,
    /// Kernel covariance (σxx, σxy, σyy).
    pub cov: (f64, f64, f64),
}

/// Scott's bandwidth factor for `n` points in two dimensions: n^(−1/6).
pub fn scott_factor_2d(n: usize) -> f64 {
    (n as f64).powf(-1.0 / 6.0)
}

impl Kde2d {
    /// The estimate of the finite pairs of `xs` and `ys` with bandwidth `factor` (0 or less:
    /// Scott's). `None` for fewer than 3 pairs or data on a line (singular covariance).
    pub fn new(xs: &[f64], ys: &[f64], factor: f64) -> Option<Kde2d> {
        let pts: Vec<(f64, f64)> = xs
            .iter()
            .zip(ys)
            .map(|(&x, &y)| (x, y))
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        let n = pts.len();
        if n < 3 {
            return None;
        }
        let f = if factor > 0.0 {
            factor
        } else {
            scott_factor_2d(n)
        };
        let nf = n as f64;
        let (mx, my) = (
            pts.iter().map(|p| p.0).sum::<f64>() / nf,
            pts.iter().map(|p| p.1).sum::<f64>() / nf,
        );
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for (x, y) in &pts {
            sxx += (x - mx) * (x - mx);
            sxy += (x - mx) * (y - my);
            syy += (y - my) * (y - my);
        }
        let k = f * f / (nf - 1.0);
        let cov = (sxx * k, sxy * k, syy * k);
        let det = cov.0 * cov.2 - cov.1 * cov.1;
        (det > 0.0 && det.is_finite()).then_some(Kde2d { pts, cov })
    }

    /// The density at (`x`, `y`).
    pub fn density(&self, x: f64, y: f64) -> f64 {
        let (a, b, c) = self.cov;
        let det = a * c - b * b;
        // Inverse of [[a, b], [b, c]].
        let (ia, ib, ic) = (c / det, -b / det, a / det);
        let norm = 1.0 / (2.0 * std::f64::consts::PI * det.sqrt() * self.pts.len() as f64);
        self.pts
            .iter()
            .map(|(px, py)| {
                let (dx, dy) = (x - px, y - py);
                (-0.5 * (ia * dx * dx + 2.0 * ib * dx * dy + ic * dy * dy)).exp()
            })
            .sum::<f64>()
            * norm
    }

    /// The grid the density is drawn on: `n` values along X and along Y over the data range
    /// widened by three kernel standard deviations on each side.
    pub fn grid(&self, n: usize) -> (Vec<f64>, Vec<f64>) {
        let n = n.max(2);
        let axis = |v: &dyn Fn(&(f64, f64)) -> f64, var: f64| {
            let lo = self.pts.iter().map(v).fold(f64::INFINITY, f64::min) - 3.0 * var.sqrt();
            let hi = self.pts.iter().map(v).fold(f64::NEG_INFINITY, f64::max) + 3.0 * var.sqrt();
            (0..n)
                .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
                .collect::<Vec<f64>>()
        };
        (axis(&|p| p.0, self.cov.0), axis(&|p| p.1, self.cov.2))
    }
}

/// The 2D kernel density of the finite pairs of `xs` and `ys` on an `n` × `n` grid (see
/// [`Kde2d`]): grid X values, grid Y values and the densities at index `j · n + i` (row j =
/// Y). `None` where [`Kde2d::new`] gives none.
pub fn kde2d(
    xs: &[f64],
    ys: &[f64],
    factor: f64,
    n: usize,
) -> Option<(Vec<f64>, Vec<f64>, Vec<f64>)> {
    let kde = Kde2d::new(xs, ys, factor)?;
    let (gx, gy) = kde.grid(n);
    let z = gy
        .iter()
        .flat_map(|y| gx.iter().map(|x| kde.density(*x, *y)).collect::<Vec<_>>())
        .collect();
    Some((gx, gy, z))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Categories a–d with 10, 40, 20, 30 (and a second "a" of 0): bars b, d, c, a and
    /// cumulative 40, 70, 90, 100 %.
    #[test]
    fn pareto_order_and_percentages() {
        let names: Vec<String> = ["a", "b", "c", "d", "a", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let p = pareto(&names, &[10.0, 40.0, 20.0, 30.0, 0.0, 5.0], true);
        assert_eq!(p.names, ["b", "d", "c", "a"]);
        assert_eq!(p.values, [40.0, 30.0, 20.0, 10.0]);
        let want = [40.0, 70.0, 90.0, 100.0];
        for (c, w) in p.cumulative_percent.iter().zip(want) {
            assert!((c - w).abs() < 1e-12);
        }
        assert_eq!(p.total(), 100.0);
        let unsorted = pareto(&names, &[10.0, 40.0, 20.0, 30.0, 0.0, 5.0], false);
        assert_eq!(unsorted.names, ["a", "b", "c", "d"]);
    }

    /// A − B = −0.1, 0.1, −0.2, 0.2, −0.3: mean −0.06, SD √(0.172/4) = 0.2073644, limits
    /// −0.06 ∓ 1.96 · SD = −0.4664342 and 0.3464342 (R: mean(d), sd(d)).
    #[test]
    fn bland_altman_bias_and_limits() {
        let a = [1.0, 2.0, 3.0, 4.0, 5.0, f64::NAN];
        let b = [1.1, 1.9, 3.2, 3.8, 5.3, 1.0];
        let ba = bland_altman(&a, &b, false).unwrap();
        assert_eq!(ba.points.len(), 5);
        assert!((ba.points[0].0 - 1.05).abs() < 1e-12 && (ba.points[0].1 + 0.1).abs() < 1e-12);
        assert!((ba.mean_difference + 0.06).abs() < 1e-12);
        assert!((ba.sd - 0.207_364_413_533_277).abs() < 1e-12);
        let (lo, hi) = ba.limits(1.96);
        assert!((lo + 0.466_434_250_525_222).abs() < 1e-12);
        assert!((hi - 0.346_434_250_525_222).abs() < 1e-12);
        let pct = bland_altman(&[2.0], &[1.0], true).unwrap();
        assert!((pct.points[0].1 - 100.0 / 1.5).abs() < 1e-12 && pct.sd == 0.0);
    }

    /// scipy.stats.gaussian_kde([[0, 1, 0, 1], [0, 0, 1, 1]]) at (0.5, 0.5), by its formula:
    /// sample covariance diag(1/3, 1/3), Scott's factor 4^(−1/6) = 2^(−1/3), kernel variance
    /// v = 2^(−2/3)/3, every point at squared distance 0.5:
    /// density = exp(−0.25/v) / (2π v) = 0.2304520…
    #[test]
    fn kde2d_matches_scipy_formula() {
        assert!((scott_factor_2d(4) - 2f64.powf(-1.0 / 3.0)).abs() < 1e-15);
        let k = Kde2d::new(&[0.0, 1.0, 0.0, 1.0], &[0.0, 0.0, 1.0, 1.0], 0.0).unwrap();
        let v = 2f64.powf(-2.0 / 3.0) / 3.0;
        assert!((k.cov.0 - v).abs() < 1e-15 && k.cov.1.abs() < 1e-15);
        let want = (-0.25 / v).exp() / (2.0 * std::f64::consts::PI * v);
        assert!((k.density(0.5, 0.5) - want).abs() < 1e-14);
        assert!((want - 0.230_452).abs() < 1e-5, "{want}");
        // An explicit factor of 1: the plain sample covariance.
        let k1 = Kde2d::new(&[0.0, 1.0, 0.0, 1.0], &[0.0, 0.0, 1.0, 1.0], 1.0).unwrap();
        assert!((k1.cov.2 - 1.0 / 3.0).abs() < 1e-15);
        // Points on a line have no 2D density.
        assert!(Kde2d::new(&[0.0, 1.0, 2.0], &[0.0, 1.0, 2.0], 0.0).is_none());
        let (gx, gy, z) = kde2d(&[0.0, 1.0, 0.0, 1.0], &[0.0, 0.0, 1.0, 1.0], 0.0, 5).unwrap();
        assert_eq!((gx.len(), gy.len(), z.len()), (5, 5, 25));
        // The grid is symmetric about (0.5, 0.5), so its middle is that point.
        assert!((z[2 * 5 + 2] - want).abs() < 1e-12);
    }
}
