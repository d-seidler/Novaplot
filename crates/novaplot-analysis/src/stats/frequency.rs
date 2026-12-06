//! Frequency counts: histograms with binning rules like `numpy.histogram_bin_edges`, and
//! counts of discrete values or text categories (STA-02, STA-10).
//!
//! # Conventions (as in NumPy)
//!
//! - Bins are half-open `[eᵢ, eᵢ₊₁)` except the last one, which also holds its right edge.
//! - Values outside the range of the edges are not counted ([`Histogram::outside`]); NaN and
//!   ±∞ are skipped ([`Histogram::missing`]).
//! - Rule-based bins are equal-width bins spanning exactly the data range (or
//!   [`HistogramOptions::range`]): the rule gives a bin width `h`, the number of bins is
//!   `⌈range / h⌉`, and the edges are `linspace(first, last, bins + 1)`. If the range is empty
//!   (all values equal) it is widened to `value ± 0.5`.

use std::collections::BTreeMap;

use super::{QuantileType, StatsError, central_moments, quantile_sorted, sorted_finite};

/// How to choose histogram bins, after `numpy.histogram_bin_edges(bins=…)`.
#[derive(Clone, Debug, PartialEq)]
pub enum BinRule {
    /// This many equal-width bins.
    Count(usize),
    /// Bins of this width, starting at the lower end of the range; the last bin may reach
    /// beyond the upper end.
    Width(f64),
    /// Explicit ascending edges (`bins + 1` values).
    Edges(Vec<f64>),
    /// `numpy` `'auto'`: the smaller width of Sturges and Freedman–Diaconis (Sturges if the
    /// IQR is zero).
    Auto,
    /// Sturges: `range / (log₂ n + 1)`.
    Sturges,
    /// Scott: `(24 √π / n)^{1/3} σ` with the population SD σ.
    Scott,
    /// Freedman–Diaconis: `2 IQR n^{−1/3}`.
    FreedmanDiaconis,
    /// Square root: `range / √n`.
    Sqrt,
    /// Rice: `range / (2 n^{1/3})`.
    Rice,
    /// Doane: `range / (1 + log₂ n + log₂(1 + |g₁| / σ_g₁))`.
    Doane,
}

/// Options of [`histogram`].
#[derive(Clone, Debug, PartialEq)]
pub struct HistogramOptions {
    /// Bin rule. Default [`BinRule::Auto`].
    pub bins: BinRule,
    /// Range `(low, high)` of the bins; values outside are not counted. `None` (default) uses
    /// the data range. Ignored for [`BinRule::Edges`].
    pub range: Option<(f64, f64)>,
}

impl Default for HistogramOptions {
    fn default() -> Self {
        Self {
            bins: BinRule::Auto,
            range: None,
        }
    }
}

/// Binned frequency counts, as returned by [`histogram`].
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    /// Bin edges, `counts.len() + 1` ascending values.
    pub edges: Vec<f64>,
    /// Bin centres.
    pub centers: Vec<f64>,
    /// Number of values in each bin.
    pub counts: Vec<usize>,
    /// `counts / n` with `n` the number of counted values.
    pub relative: Vec<f64>,
    /// Running sum of `counts`.
    pub cumulative: Vec<usize>,
    /// Running sum of `relative` (ends at 1).
    pub cumulative_relative: Vec<f64>,
    /// Probability density `counts / (n · width)`, integrating to 1 (`numpy` `density=True`).
    pub density: Vec<f64>,
    /// Number of counted values (inside the edges).
    pub n: usize,
    /// Number of finite values outside the edges.
    pub outside: usize,
    /// Number of skipped values (NaN or ±∞).
    pub missing: usize,
}

/// Bin edges for `values` like `numpy.histogram_bin_edges` (finite values only).
///
/// Fails for an empty sample with a rule that needs data, a non-positive count or width, a
/// reversed range, or edges that are not strictly increasing.
pub fn histogram_bin_edges(
    values: &[f64],
    opts: &HistogramOptions,
) -> Result<Vec<f64>, StatsError> {
    let x = sorted_finite(values);
    edges_sorted(&x, opts)
}

/// [`histogram_bin_edges`] for ascending finite `x`.
pub(crate) fn edges_sorted(x: &[f64], opts: &HistogramOptions) -> Result<Vec<f64>, StatsError> {
    if let BinRule::Edges(e) = &opts.bins {
        if e.len() < 2 || e.iter().any(|v| !v.is_finite()) || e.windows(2).any(|w| w[0] >= w[1]) {
            return Err(StatsError::InvalidParameter(
                "bin edges must be at least 2 finite, strictly increasing values".into(),
            ));
        }
        return Ok(e.clone());
    }
    let (mut first, mut last) = match opts.range {
        Some((lo, hi)) => {
            if !(lo.is_finite() && hi.is_finite() && lo <= hi) {
                return Err(StatsError::InvalidParameter(format!(
                    "histogram range must be finite with low ≤ high, got ({lo}, {hi})"
                )));
            }
            (lo, hi)
        }
        None => match (x.first(), x.last()) {
            (Some(&a), Some(&b)) => (a, b),
            _ => (0.0, 1.0),
        },
    };
    if first == last {
        first -= 0.5;
        last += 0.5;
    }
    let span = last - first;
    let bins = match &opts.bins {
        BinRule::Count(k) => {
            if *k == 0 {
                return Err(StatsError::InvalidParameter(
                    "number of bins must be at least 1".into(),
                ));
            }
            *k
        }
        BinRule::Width(w) => {
            if !(w.is_finite() && *w > 0.0) {
                return Err(StatsError::InvalidParameter(format!(
                    "bin width must be positive, got {w}"
                )));
            }
            let k = ((span / w) * (1.0 - 1e-12)).ceil().max(1.0);
            check_bin_count(k)?;
            let mut k = k as usize;
            // The forgiving rounding above must not leave the maximum beyond the last edge.
            if first + k as f64 * w < last {
                k += 1;
            }
            return Ok((0..=k).map(|i| first + i as f64 * w).collect());
        }
        rule => {
            // Rules see only the values inside the range, like numpy.
            let inside: Vec<f64> = x
                .iter()
                .copied()
                .filter(|v| (first..=last).contains(v))
                .collect();
            if inside.is_empty() {
                return Err(StatsError::TooFewValues { needed: 1, got: 0 });
            }
            let width = rule_width(rule, &inside);
            if width > 0.0 {
                let k = (span / width).ceil();
                check_bin_count(k)?;
                k as usize
            } else {
                1
            }
        }
    };
    check_bin_count(bins as f64)?;
    Ok(linspace(first, last, bins + 1))
}

/// Most bins a histogram may have (more would exhaust memory instead of failing).
const MAX_BINS: f64 = 1e7;

/// Fails if `k` bins are more than [`MAX_BINS`].
fn check_bin_count(k: f64) -> Result<(), StatsError> {
    if k <= MAX_BINS {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "too many histogram bins ({k:.3e}, at most {MAX_BINS:.0e}); use wider bins"
        )))
    }
}

/// `n` evenly spaced values from `a` to `b` inclusive (`n ≥ 2`), exact at both ends.
fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    let step = (b - a) / (n - 1) as f64;
    (0..n)
        .map(|i| if i == n - 1 { b } else { a + i as f64 * step })
        .collect()
}

/// Bin width of a rule for ascending, non-empty `x` (0 if undefined).
fn rule_width(rule: &BinRule, x: &[f64]) -> f64 {
    let n = x.len() as f64;
    let ptp = x[x.len() - 1] - x[0];
    let sd = || central_moments(x).sd_pop();
    let fd = || {
        let iqr =
            quantile_sorted(x, 0.75, QuantileType::R7) - quantile_sorted(x, 0.25, QuantileType::R7);
        2.0 * iqr * n.powf(-1.0 / 3.0)
    };
    let sturges = || ptp / (n.log2() + 1.0);
    match rule {
        BinRule::Sturges => sturges(),
        BinRule::Scott => (24.0 * std::f64::consts::PI.sqrt() / n).cbrt() * sd(),
        BinRule::FreedmanDiaconis => fd(),
        BinRule::Sqrt => ptp / n.sqrt(),
        BinRule::Rice => ptp / (2.0 * n.cbrt()),
        BinRule::Doane => {
            if x.len() <= 2 {
                return 0.0;
            }
            let sg1 = (6.0 * (n - 2.0) / ((n + 1.0) * (n + 3.0))).sqrt();
            let mo = central_moments(x);
            if mo.m2 <= 0.0 {
                return 0.0;
            }
            let g1 = mo.skewness();
            ptp / (1.0 + n.log2() + (1.0 + g1.abs() / sg1).log2())
        }
        _ => {
            let f = fd();
            if f > 0.0 { f.min(sturges()) } else { sturges() }
        }
    }
}

/// Frequency counts of `values` in bins, with relative, cumulative and density columns.
pub fn histogram(values: &[f64], opts: &HistogramOptions) -> Result<Histogram, StatsError> {
    let x = sorted_finite(values);
    let missing = values.len() - x.len();
    let edges = edges_sorted(&x, opts)?;
    let mut h = histogram_with_edges(&x, edges);
    h.missing = missing;
    Ok(h)
}

/// Counts of ascending finite `x` in the bins `edges` (valid, ascending).
pub(crate) fn histogram_with_edges(x: &[f64], edges: Vec<f64>) -> Histogram {
    let bins = edges.len() - 1;
    let (lo, hi) = (edges[0], edges[bins]);
    let mut counts = vec![0usize; bins];
    let mut outside = 0;
    for &v in x {
        if v < lo || v > hi {
            outside += 1;
            continue;
        }
        let i = edges
            .partition_point(|&e| e <= v)
            .saturating_sub(1)
            .min(bins - 1);
        counts[i] += 1;
    }
    let n = x.len() - outside;
    let nf = n as f64;
    let relative: Vec<f64> = counts.iter().map(|&c| c as f64 / nf).collect();
    let mut run = 0;
    let cumulative: Vec<usize> = counts
        .iter()
        .map(|&c| {
            run += c;
            run
        })
        .collect();
    let cumulative_relative = cumulative.iter().map(|&c| c as f64 / nf).collect();
    let density = counts
        .iter()
        .zip(edges.windows(2))
        .map(|(&c, w)| c as f64 / (nf * (w[1] - w[0])))
        .collect();
    Histogram {
        centers: edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect(),
        edges,
        counts,
        relative,
        cumulative,
        cumulative_relative,
        density,
        n,
        outside,
        missing: 0,
    }
}

/// Counts of distinct values or categories, as returned by [`count_values`] and
/// [`count_categories`].
#[derive(Clone, Debug, PartialEq)]
pub struct FrequencyTable<K> {
    /// Distinct values in ascending order.
    pub values: Vec<K>,
    /// How often each value occurs.
    pub counts: Vec<usize>,
    /// `counts / n`.
    pub relative: Vec<f64>,
    /// Running sum of `counts`.
    pub cumulative: Vec<usize>,
    /// Running sum of `relative` (ends at 1).
    pub cumulative_relative: Vec<f64>,
    /// Total number of counted values.
    pub n: usize,
}

impl<K: Clone> FrequencyTable<K> {
    fn from_pairs(pairs: Vec<(K, usize)>) -> Self {
        let n: usize = pairs.iter().map(|p| p.1).sum();
        let nf = n as f64;
        let (values, counts): (Vec<K>, Vec<usize>) = pairs.into_iter().unzip();
        let mut run = 0;
        let cumulative: Vec<usize> = counts
            .iter()
            .map(|&c| {
                run += c;
                run
            })
            .collect();
        Self {
            relative: counts.iter().map(|&c| c as f64 / nf).collect(),
            cumulative_relative: cumulative.iter().map(|&c| c as f64 / nf).collect(),
            cumulative,
            values,
            counts,
            n,
        }
    }

    /// The same table ordered by descending count (ties keep ascending value order), with
    /// the cumulative columns recomputed (Pareto order).
    pub fn sorted_by_count(&self) -> Self {
        let mut pairs: Vec<(K, usize)> = self
            .values
            .iter()
            .cloned()
            .zip(self.counts.iter().copied())
            .collect();
        pairs.sort_by_key(|p| std::cmp::Reverse(p.1));
        Self::from_pairs(pairs)
    }
}

/// Counts of the distinct finite values in `values` (NaN and ±∞ skipped), ascending — like
/// `numpy.unique(x, return_counts=True)`. Values compare exactly; `-0.0` counts as `0.0`.
pub fn count_values(values: &[f64]) -> FrequencyTable<f64> {
    let x = sorted_finite(values);
    let pairs = x
        .chunk_by(|a, b| a == b)
        .map(|run| (run[0] + 0.0, run.len()))
        .collect();
    FrequencyTable::from_pairs(pairs)
}

/// Counts of the distinct categories (e.g. text labels) in `items`, in ascending key order.
pub fn count_categories<K: Ord + Clone>(items: &[K]) -> FrequencyTable<K> {
    let mut map: BTreeMap<&K, usize> = BTreeMap::new();
    for k in items {
        *map.entry(k).or_default() += 1;
    }
    FrequencyTable::from_pairs(map.into_iter().map(|(k, c)| (k.clone(), c)).collect())
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    fn opts(bins: BinRule) -> HistogramOptions {
        HistogramOptions { bins, range: None }
    }

    #[test]
    fn numpy_histogram_docstring() {
        // numpy.histogram([1, 2, 1], bins=[0, 1, 2, 3]) = ([0, 2, 1], [0, 1, 2, 3])
        let h = histogram(
            &[1.0, 2.0, 1.0],
            &opts(BinRule::Edges(vec![0.0, 1.0, 2.0, 3.0])),
        )
        .unwrap();
        assert_eq!(h.counts, vec![0, 2, 1]);
        // numpy.histogram([[1, 2, 1], [1, 0, 1]], bins=[0, 1, 2, 3]) = ([1, 4, 1], …)
        let h = histogram(
            &[1.0, 2.0, 1.0, 1.0, 0.0, 1.0],
            &opts(BinRule::Edges(vec![0.0, 1.0, 2.0, 3.0])),
        )
        .unwrap();
        assert_eq!(h.counts, vec![1, 4, 1]);
        assert_eq!(h.cumulative, vec![1, 5, 6]);
        assert_eq!(h.cumulative_relative[2], 1.0);
        // numpy.histogram(np.arange(4), bins=np.arange(5), density=True)
        //   = ([0.25, 0.25, 0.25, 0.25], [0, 1, 2, 3, 4])
        let h = histogram(
            &[0.0, 1.0, 2.0, 3.0],
            &opts(BinRule::Edges(vec![0.0, 1.0, 2.0, 3.0, 4.0])),
        )
        .unwrap();
        assert_eq!(h.density, vec![0.25; 4]);
        assert_eq!(h.centers, vec![0.5, 1.5, 2.5, 3.5]);
    }

    #[test]
    fn numpy_bin_edges_docstring() {
        // numpy.histogram_bin_edges([0, 0, 0, 1, 2, 3, 3, 4, 5], bins='auto', range=(0, 1))
        //   = [0, 0.25, 0.5, 0.75, 1]
        let arr = [0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 4.0, 5.0];
        let e = histogram_bin_edges(
            &arr,
            &HistogramOptions {
                bins: BinRule::Auto,
                range: Some((0.0, 1.0)),
            },
        )
        .unwrap();
        assert_eq!(e, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        // numpy.histogram_bin_edges(arr, bins=2) = [0, 2.5, 5]
        assert_eq!(
            histogram_bin_edges(&arr, &opts(BinRule::Count(2))).unwrap(),
            vec![0.0, 2.5, 5.0]
        );
        // bins='auto' on the full range: FD width 2·3·9^(-1/3) = 2.885, Sturges 5/4.17 = 1.199
        // → ⌈5 / 1.199⌉ = 5 bins (numpy gives [0, 1, 2, 3, 4, 5]).
        let e = histogram_bin_edges(&arr, &opts(BinRule::Auto)).unwrap();
        assert_eq!(e, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        // 'fd' alone: ⌈5 / 2.885⌉ = 2 bins; 'sqrt': 5/3 → 3 bins; 'rice': 5/(2·9^⅓) = 1.20
        // → 5 bins.
        assert_eq!(
            histogram_bin_edges(&arr, &opts(BinRule::FreedmanDiaconis))
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            histogram_bin_edges(&arr, &opts(BinRule::Sqrt))
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            histogram_bin_edges(&arr, &opts(BinRule::Rice))
                .unwrap()
                .len(),
            6
        );
    }

    #[test]
    fn scott_and_doane_widths() {
        // Scott on 0..100: σ = 28.866, width = (24√π/100)^(1/3)·σ = 21.71 → ⌈99/21.71⌉ = 5.
        let x: Vec<f64> = (0..100).map(f64::from).collect();
        let e = histogram_bin_edges(&x, &opts(BinRule::Scott)).unwrap();
        assert_eq!(e.len(), 6);
        // Doane on symmetric data has g₁ = 0 → width = 99 / (1 + log₂ 100) = 13.0 → 8 bins.
        let e = histogram_bin_edges(&x, &opts(BinRule::Doane)).unwrap();
        assert_eq!(e.len(), 9);
        // Sturges: 99 / (log₂ 100 + 1) → 8 bins.
        assert_eq!(
            histogram_bin_edges(&x, &opts(BinRule::Sturges))
                .unwrap()
                .len(),
            9
        );
    }

    #[test]
    fn width_rule_and_range() {
        let x = [0.2, 1.0, 2.5, 3.0, 9.0];
        let h = histogram(&x, &opts(BinRule::Width(1.0))).unwrap();
        assert_close(h.edges[0], 0.2, 1e-15);
        assert_eq!(h.counts.len(), 9);
        assert_close(*h.edges.last().unwrap(), 9.2, 1e-12);
        assert_eq!(h.n, 5);
        // Values outside an explicit range are counted in `outside`.
        let h = histogram(
            &[0.0, 0.5, 1.0, 2.0, f64::NAN],
            &HistogramOptions {
                bins: BinRule::Count(2),
                range: Some((0.0, 1.0)),
            },
        )
        .unwrap();
        assert_eq!(h.counts, vec![1, 2]);
        assert_eq!((h.n, h.outside, h.missing), (3, 1, 1));
    }

    #[test]
    fn width_rule_keeps_maximum_and_limits_bin_count() {
        // span/width = 3 + 1.2·10⁻¹² was rounded down to 3 bins ending at 3.0, so the maximum
        // fell outside.
        let h = histogram(&[0.0, 3.0000000000012], &opts(BinRule::Width(1.0))).unwrap();
        assert_eq!((h.n, h.outside), (2, 0));
        assert_eq!(h.counts, vec![1, 0, 0, 1]);
        // A tiny width (or count) fails instead of allocating 10¹⁵ edges.
        assert!(histogram(&[0.0, 1e6], &opts(BinRule::Width(1e-9))).is_err());
        assert!(histogram(&[0.0, 1.0], &opts(BinRule::Count(usize::MAX))).is_err());
        // FD width from a tiny IQR next to a far outlier.
        let mut x: Vec<f64> = (0..100).map(|i| i as f64 * 1e-12).collect();
        x.push(1e12);
        assert!(histogram(&x, &opts(BinRule::FreedmanDiaconis)).is_err());
    }

    #[test]
    fn constant_and_bad_input() {
        // numpy widens an empty range by ±0.5.
        let e = histogram_bin_edges(&[3.0, 3.0, 3.0], &opts(BinRule::Auto)).unwrap();
        assert_eq!(e, vec![2.5, 3.5]);
        let h = histogram(&[3.0, 3.0], &opts(BinRule::Count(2))).unwrap();
        assert_eq!(h.counts, vec![0, 2]);
        assert!(histogram(&[], &opts(BinRule::Sturges)).is_err());
        assert!(histogram(&[1.0], &opts(BinRule::Count(0))).is_err());
        assert!(histogram(&[1.0], &opts(BinRule::Width(-1.0))).is_err());
        assert!(histogram(&[1.0], &opts(BinRule::Edges(vec![1.0, 1.0]))).is_err());
        let bad_range = HistogramOptions {
            bins: BinRule::Count(3),
            range: Some((2.0, 1.0)),
        };
        assert!(histogram(&[1.0], &bad_range).is_err());
    }

    #[test]
    fn discrete_counts() {
        let t = count_values(&[3.0, 1.0, 3.0, 2.0, 3.0, f64::NAN, -0.0, 0.0]);
        assert_eq!(t.values, vec![0.0, 1.0, 2.0, 3.0]);
        assert_eq!(t.counts, vec![2, 1, 1, 3]);
        assert_eq!(t.cumulative, vec![2, 3, 4, 7]);
        assert_eq!(t.n, 7);
        assert_close(t.relative[3], 3.0 / 7.0, 1e-15);
        let p = t.sorted_by_count();
        assert_eq!(p.values, vec![3.0, 0.0, 1.0, 2.0]);
        assert_eq!(p.cumulative, vec![3, 5, 6, 7]);

        let c = count_categories(&["b", "a", "b", "c", "b"]);
        assert_eq!(c.values, vec!["a", "b", "c"]);
        assert_eq!(c.counts, vec![1, 3, 1]);
        assert_eq!(c.cumulative_relative[2], 1.0);
        assert_eq!(count_categories::<&str>(&[]).n, 0);
    }
}
