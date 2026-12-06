//! Small descriptive statistics for the statistical plot kinds: quantiles, histogram bins,
//! Gaussian kernel density estimates, box plot summaries and probability plot positions.
//!
//! Conventions follow numpy/scipy: quantiles use numpy's default (linear interpolation,
//! "R-7"), histogram bin rules and edges follow `numpy.histogram_bin_edges`, the KDE follows
//! `scipy.stats.gaussian_kde` and the QQ positions follow `scipy.stats.probplot`.
//! (`novaplot-plot` must not depend on `novaplot-analysis`, so these live here.)

use crate::axis::{normal_cdf, normal_quantile};
use crate::stat_style::{BandwidthRule, BinRule, WhiskerRule};

/// Most bins a histogram gets (more would be invisible and slow).
pub const MAX_BINS: usize = 10_000;

/// The finite values of `v`, sorted ascending.
pub fn sorted_finite(v: &[f64]) -> Vec<f64> {
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    s.sort_by(f64::total_cmp);
    s
}

/// Quantile `p` (0…1) of sorted values with linear interpolation (numpy's default, R type 7):
/// position h = (n − 1)·p between the order statistics. NaN for no values.
pub fn quantile(sorted: &[f64], p: f64) -> f64 {
    let n = sorted.len();
    if n == 0 || !p.is_finite() {
        return f64::NAN;
    }
    let h = (n - 1) as f64 * p.clamp(0.0, 1.0);
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

/// Arithmetic mean (NaN for no values).
pub fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.iter().sum::<f64>() / v.len() as f64
}

/// Standard deviation with `ddof` delta degrees of freedom (0: population, 1: sample).
/// NaN if there are not more than `ddof` values.
pub fn std_dev(v: &[f64], ddof: usize) -> f64 {
    if v.len() <= ddof {
        return f64::NAN;
    }
    let m = mean(v);
    let ss: f64 = v.iter().map(|x| (x - m) * (x - m)).sum();
    (ss / (v.len() - ddof) as f64).sqrt()
}

/// Density of the standard normal distribution.
pub fn normal_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// Bin width of an automatic rule for sorted values, as in `numpy.histogram_bin_edges`
/// (Scott uses the population standard deviation). `None` for [`BinRule::Count`] and
/// [`BinRule::Width`]. May be zero (e.g. Freedman–Diaconis with IQR = 0).
pub fn rule_width(rule: BinRule, sorted: &[f64]) -> Option<f64> {
    let n = sorted.len() as f64;
    if sorted.is_empty() {
        return Some(0.0);
    }
    let range = sorted[sorted.len() - 1] - sorted[0];
    let sturges = range / (n.log2() + 1.0);
    let fd = 2.0 * (quantile(sorted, 0.75) - quantile(sorted, 0.25)) * n.powf(-1.0 / 3.0);
    Some(match rule {
        BinRule::Sturges => sturges,
        BinRule::FreedmanDiaconis => fd,
        BinRule::Scott => {
            (24.0 * std::f64::consts::PI.sqrt() / n).powf(1.0 / 3.0) * std_dev(sorted, 0)
        }
        // numpy "auto": FD unless it degenerates, but never wider than Sturges.
        BinRule::Auto => {
            if fd > 0.0 {
                fd.min(sturges)
            } else {
                sturges
            }
        }
        BinRule::Count | BinRule::Width => return None,
    })
}

/// Bin edges for sorted values.
///
/// Automatic rules and a bin count give equal bins from the smallest to the largest value
/// (numpy: `ceil(range / width)` bins, at least one), a fixed width gives edges at multiples
/// of the width. `start` moves the left edge of the first bin. A zero range is widened to
/// ±0.5 around the value, as numpy does.
pub fn bin_edges(
    sorted: &[f64],
    rule: BinRule,
    count: usize,
    width: f64,
    start: Option<f64>,
) -> Vec<f64> {
    let (Some(&min), Some(&max)) = (sorted.first(), sorted.last()) else {
        return Vec::new();
    };
    let (mut lo, mut hi) = (min, max);
    if hi <= lo {
        // Huge values: widen by enough to change them, staying finite.
        let d = 0.5f64.max(lo.abs() * f64::EPSILON * 4.0);
        (lo, hi) = ((lo - d).max(-f64::MAX), (hi + d).min(f64::MAX));
    }
    if let Some(s) = start.filter(|s| s.is_finite() && *s < hi) {
        lo = s;
    }
    let linspace = |lo: f64, hi: f64, n: usize| -> Vec<f64> {
        let n = n.clamp(1, MAX_BINS);
        let mut edges: Vec<f64> = (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64;
                if i == n {
                    hi
                } else if (hi - lo).is_finite() {
                    lo + (hi - lo) * t
                } else {
                    // The span overflows (e.g. ±f64::MAX).
                    lo * (1.0 - t) + hi * t
                }
            })
            .collect();
        // Bins narrower than the precision of the values collapse.
        edges.dedup();
        edges
    };
    match rule {
        BinRule::Count => linspace(lo, hi, count),
        BinRule::Width => {
            if !(width > 0.0 && width.is_finite()) {
                return linspace(lo, hi, 1);
            }
            let first = if start.is_some() {
                lo
            } else {
                (lo / width).floor() * width
            };
            let n = (((hi - first) / width).ceil() as usize).max(1);
            if n > MAX_BINS {
                return linspace(first, hi, MAX_BINS);
            }
            // The last edge must not fall short of the largest value by rounding.
            let mut edges: Vec<f64> = (0..=n).map(|i| first + i as f64 * width).collect();
            if edges[n] < hi {
                edges.push(first + (n + 1) as f64 * width);
            }
            edges.dedup();
            edges
        }
        _ => {
            let w = rule_width(rule, sorted).unwrap_or(0.0);
            let n = if w > 0.0 && w.is_finite() {
                ((hi - lo) / w).ceil() as usize
            } else {
                1
            };
            linspace(lo, hi, n)
        }
    }
}

/// Number of values in each bin. Bins are half-open `[a, b)` except the last, which also
/// holds its right edge (numpy). Values outside the edges are not counted.
pub fn bin_counts(sorted: &[f64], edges: &[f64]) -> Vec<f64> {
    let nb = edges.len().saturating_sub(1);
    let mut counts = vec![0.0; nb];
    if nb == 0 {
        return counts;
    }
    let last = edges[nb];
    for &v in sorted {
        if v < edges[0] || v > last {
            continue;
        }
        let i = if v == last {
            nb - 1
        } else {
            edges.partition_point(|e| *e <= v) - 1
        };
        counts[i.min(nb - 1)] += 1.0;
    }
    counts
}

/// Bandwidth (kernel standard deviation) of a Gaussian KDE as in `scipy.stats.gaussian_kde`:
/// the rule's factor (Scott n^(−1/5), Silverman (3n/4)^(−1/5)) times the sample standard
/// deviation, times `adjust`. NaN for fewer than two values; zero for constant data.
pub fn kde_bandwidth(sorted: &[f64], rule: BandwidthRule, adjust: f64) -> f64 {
    let n = sorted.len() as f64;
    let factor = match rule {
        BandwidthRule::Scott => n.powf(-0.2),
        BandwidthRule::Silverman => (n * 3.0 / 4.0).powf(-0.2),
    };
    factor * std_dev(sorted, 1) * adjust
}

/// Gaussian kernel density estimate of `values` with bandwidth `h` at `x`.
pub fn kde(values: &[f64], h: f64, x: f64) -> f64 {
    if values.is_empty() || h.is_nan() || h <= 0.0 {
        return f64::NAN;
    }
    values.iter().map(|v| normal_pdf((x - v) / h)).sum::<f64>() / (values.len() as f64 * h)
}

/// Cumulative distribution of the Gaussian KDE of `values` with bandwidth `h` at `x`.
pub fn kde_cdf(values: &[f64], h: f64, x: f64) -> f64 {
    if values.is_empty() || h.is_nan() || h <= 0.0 {
        return f64::NAN;
    }
    values.iter().map(|v| normal_cdf((x - v) / h)).sum::<f64>() / values.len() as f64
}

/// Summary drawn by a box plot.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxStats {
    /// First quartile (bottom of the box).
    pub q1: f64,
    /// Median.
    pub median: f64,
    /// Third quartile (top of the box).
    pub q3: f64,
    /// End of the lower whisker.
    pub whisker_lo: f64,
    /// End of the upper whisker.
    pub whisker_hi: f64,
    /// Arithmetic mean.
    pub mean: f64,
    /// Lower end of the notch: median − 1.57·IQR/√n (McGill et al., as matplotlib).
    pub notch_lo: f64,
    /// Upper end of the notch.
    pub notch_hi: f64,
    /// Values beyond the whiskers.
    pub outliers: Vec<f64>,
}

/// Box plot summary of sorted values (`None` for no values). Quartiles use [`quantile`]; with
/// [`WhiskerRule::Tukey`] the whiskers end at the most extreme values within 1.5 IQR of the
/// box (matplotlib), with percentile rules at the percentiles themselves.
pub fn box_stats(sorted: &[f64], rule: WhiskerRule) -> Option<BoxStats> {
    let (&min, &max) = (sorted.first()?, sorted.last()?);
    let (q1, median, q3) = (
        quantile(sorted, 0.25),
        quantile(sorted, 0.5),
        quantile(sorted, 0.75),
    );
    let iqr = q3 - q1;
    let (whisker_lo, whisker_hi) = match rule {
        WhiskerRule::Tukey => {
            let (lo_fence, hi_fence) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
            let lo = sorted
                .iter()
                .copied()
                .find(|v| *v >= lo_fence)
                .unwrap_or(min);
            let hi = sorted
                .iter()
                .rev()
                .copied()
                .find(|v| *v <= hi_fence)
                .unwrap_or(max);
            // The whiskers never reach into the box.
            (lo.min(q1), hi.max(q3))
        }
        WhiskerRule::MinMax => (min, max),
        WhiskerRule::P5To95 => (quantile(sorted, 0.05), quantile(sorted, 0.95)),
        WhiskerRule::P10To90 => (quantile(sorted, 0.10), quantile(sorted, 0.90)),
    };
    let outliers = sorted
        .iter()
        .copied()
        .filter(|v| *v < whisker_lo || *v > whisker_hi)
        .collect();
    let half_notch = 1.57 * iqr / (sorted.len() as f64).sqrt();
    Some(BoxStats {
        q1,
        median,
        q3,
        whisker_lo,
        whisker_hi,
        mean: mean(sorted),
        notch_lo: median - half_notch,
        notch_hi: median + half_notch,
        outliers,
    })
}

/// Probability plot positions of `n` ordered values (Filliben's estimate, as
/// `scipy.stats.probplot`): m₁ = 1 − mₙ, mₙ = 0.5^(1/n), mᵢ = (i − 0.3175)/(n + 0.365).
pub fn plot_positions(n: usize) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    let nf = n as f64;
    let last = 0.5f64.powf(1.0 / nf);
    (1..=n)
        .map(|i| {
            if i == n {
                last
            } else if i == 1 {
                1.0 - last
            } else {
                (i as f64 - 0.3175) / (nf + 0.365)
            }
        })
        .collect()
}

/// Normal QQ points of sorted values: (theoretical quantile, value).
pub fn qq_points(sorted: &[f64]) -> Vec<(f64, f64)> {
    plot_positions(sorted.len())
        .into_iter()
        .map(normal_quantile)
        .zip(sorted.iter().copied())
        .collect()
}

/// Reference line of a normal QQ plot through the first and third quartiles (as R's
/// `qqline`): (slope, intercept) with value = intercept + slope · theoretical quantile.
pub fn qq_line(sorted: &[f64]) -> Option<(f64, f64)> {
    let (y1, y3) = (quantile(sorted, 0.25), quantile(sorted, 0.75));
    let (x1, x3) = (normal_quantile(0.25), normal_quantile(0.75));
    let slope = (y3 - y1) / (x3 - x1);
    let intercept = y1 - slope * x1;
    (slope.is_finite() && intercept.is_finite()).then_some((slope, intercept))
}

/// Deterministic jitter in −0.5…0.5 for item `i` with `seed` (SplitMix64), so redrawing
/// and exports give the same picture.
pub fn jitter(seed: u64, i: u64) -> f64 {
    let mut z = seed
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(i.wrapping_add(1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64 - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    #[test]
    fn bin_edges_of_extreme_values_are_finite_and_increasing() {
        let rules = [
            BinRule::Auto,
            BinRule::Sturges,
            BinRule::Count,
            BinRule::Width,
        ];
        for values in [
            vec![-f64::MAX, 0.0, f64::MAX],
            vec![1e300, 1e300],
            vec![1e20, 1e20, 1e20],
            vec![-f64::MAX, -f64::MAX],
            vec![1e20, 1e20 + 16384.0],
        ] {
            for rule in rules {
                let e = bin_edges(&values, rule, 10, 2.0, None);
                assert!(e.len() >= 2, "{values:?} {rule:?}");
                assert!(
                    e.iter().all(|v| v.is_finite()),
                    "{values:?} {rule:?}: {e:?}"
                );
                assert!(
                    e.windows(2).all(|w| w[1] > w[0]),
                    "{values:?} {rule:?}: {e:?}"
                );
                let counts = bin_counts(&values, &e);
                assert_eq!(counts.iter().sum::<f64>(), values.len() as f64, "{e:?}");
            }
        }
    }

    /// numpy.percentile([1, 2, 3, 4], [0, 25, 50, 75, 100]) = [1, 1.75, 2.5, 3.25, 4].
    #[test]
    fn quantiles_match_numpy_default() {
        let s = [1.0, 2.0, 3.0, 4.0];
        for (p, q) in [
            (0.0, 1.0),
            (0.25, 1.75),
            (0.5, 2.5),
            (0.75, 3.25),
            (1.0, 4.0),
        ] {
            assert!(close(quantile(&s, p), q, 1e-15), "{p}");
        }
        assert!(quantile(&[], 0.5).is_nan());
        assert_eq!(quantile(&[7.0], 0.3), 7.0);
        assert_eq!(sorted_finite(&[3.0, f64::NAN, 1.0]), vec![1.0, 3.0]);
        // Sample and population standard deviation of 1…8: variance (n² − 1)/12 = 5.25.
        let v: Vec<f64> = (1..=8).map(f64::from).collect();
        assert!(close(std_dev(&v, 0), 5.25f64.sqrt(), 1e-15));
        assert!(close(std_dev(&v, 1), (5.25f64 * 8.0 / 7.0).sqrt(), 1e-15));
    }

    /// numpy.histogram_bin_edges(np.arange(1, 9), bins=rule), derived by hand:
    /// range 7, n = 8, IQR 3.5, σ = √5.25.
    #[test]
    fn bin_rules_match_numpy() {
        let s: Vec<f64> = (1..=8).map(f64::from).collect();
        // Sturges: width 7/(log₂8 + 1) = 1.75 → 4 bins.
        assert!(close(
            rule_width(BinRule::Sturges, &s).unwrap(),
            1.75,
            1e-15
        ));
        let e = bin_edges(&s, BinRule::Sturges, 0, 0.0, None);
        assert_eq!(e, vec![1.0, 2.75, 4.5, 6.25, 8.0]);
        assert_eq!(bin_counts(&s, &e), vec![2.0, 2.0, 2.0, 2.0]);
        // FD: 2·3.5·8^(−1/3) = 3.5 → 2 bins.
        assert!(close(
            rule_width(BinRule::FreedmanDiaconis, &s).unwrap(),
            3.5,
            1e-15
        ));
        assert_eq!(
            bin_edges(&s, BinRule::FreedmanDiaconis, 0, 0.0, None).len(),
            3
        );
        // Scott: (24√π/8)^(1/3)·√5.25 ≈ 4.0 → 2 bins.
        let scott = (3.0 * std::f64::consts::PI.sqrt()).cbrt() * 5.25f64.sqrt();
        assert!(close(rule_width(BinRule::Scott, &s).unwrap(), scott, 1e-14));
        assert_eq!(bin_edges(&s, BinRule::Scott, 0, 0.0, None).len(), 3);
        // Auto: min(FD, Sturges) = 1.75 → 4 bins.
        assert_eq!(bin_edges(&s, BinRule::Auto, 0, 0.0, None).len(), 5);
        // Bin count: linspace(min, max, n + 1).
        assert_eq!(
            bin_edges(&s, BinRule::Count, 7, 0.0, None),
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
        );
        // Bin width 3 from a multiple of the width: 0, 3, 6, 9.
        let e = bin_edges(&s, BinRule::Width, 0, 3.0, None);
        assert_eq!(e, vec![0.0, 3.0, 6.0, 9.0]);
        assert_eq!(bin_counts(&s, &e), vec![2.0, 3.0, 3.0]);
        // Explicit start.
        let e = bin_edges(&s, BinRule::Width, 0, 2.0, Some(0.5));
        assert_eq!(e, vec![0.5, 2.5, 4.5, 6.5, 8.5]);
        // Constant data: one bin of width 1 around the value (numpy).
        assert_eq!(
            bin_edges(&[2.0, 2.0], BinRule::Auto, 0, 0.0, None),
            vec![1.5, 2.5]
        );
        assert!(bin_edges(&[], BinRule::Auto, 0, 0.0, None).is_empty());
        // The right edge belongs to the last bin; values outside are dropped.
        assert_eq!(
            bin_counts(&[0.0, 1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]),
            vec![1.0, 2.0]
        );
    }

    /// scipy.stats.gaussian_kde factors: Scott n^(−1/5), Silverman (3n/4)^(−1/5), times
    /// the sample standard deviation. With n = 32 the Scott factor is exactly 1/2.
    #[test]
    fn kde_matches_scipy_conventions() {
        let v: Vec<f64> = (0..32)
            .map(|i| if i % 2 == 0 { -1.0 } else { 1.0 })
            .collect();
        let s = sorted_finite(&v);
        let sd = (32.0f64 / 31.0).sqrt();
        assert!(close(
            kde_bandwidth(&s, BandwidthRule::Scott, 1.0),
            0.5 * sd,
            1e-14
        ));
        assert!(close(
            kde_bandwidth(&s, BandwidthRule::Silverman, 2.0),
            2.0 * 24f64.powf(-0.2) * sd,
            1e-14
        ));
        // One value: a normal density with σ = h.
        assert!(close(
            kde(&[0.0], 2.0, 0.0),
            1.0 / (2.0 * (2.0 * std::f64::consts::PI).sqrt()),
            1e-15
        ));
        assert!(close(kde(&[1.0, 3.0], 1.0, 2.0), normal_pdf(1.0), 1e-15));
        assert!(close(kde_cdf(&[1.0, 3.0], 1.0, 2.0), 0.5, 1e-12));
        // The density integrates to 1 (trapezoids).
        let h = 0.3;
        let area: f64 = (0..4000)
            .map(|i| kde(&s, h, -5.0 + f64::from(i) * 0.0025) * 0.0025)
            .sum();
        assert!(close(area, 1.0, 1e-6), "{area}");
    }

    /// matplotlib.cbook.boxplot_stats([1, …, 8, 100]): q1 3, median 5, q3 7, whiskers 1
    /// and 8, flier 100; notch 5 ± 1.57·4/3.
    #[test]
    fn box_stats_match_matplotlib() {
        let mut v: Vec<f64> = (1..=8).map(f64::from).collect();
        v.push(100.0);
        let b = box_stats(&v, WhiskerRule::Tukey).unwrap();
        assert_eq!((b.q1, b.median, b.q3), (3.0, 5.0, 7.0));
        assert_eq!((b.whisker_lo, b.whisker_hi), (1.0, 8.0));
        assert_eq!(b.outliers, vec![100.0]);
        assert!(close(b.mean, 136.0 / 9.0, 1e-15));
        assert!(close(b.notch_hi - b.median, 1.57 * 4.0 / 3.0, 1e-15));
        let m = box_stats(&v, WhiskerRule::MinMax).unwrap();
        assert_eq!((m.whisker_lo, m.whisker_hi), (1.0, 100.0));
        assert!(m.outliers.is_empty());
        // 5th/95th percentile of 9 values: positions 0.4 and 7.6.
        let p = box_stats(&v, WhiskerRule::P5To95).unwrap();
        assert!(close(p.whisker_lo, 1.4, 1e-14) && close(p.whisker_hi, 8.0 + 0.6 * 92.0, 1e-14));
        assert_eq!(p.outliers, vec![1.0, 100.0]);
        assert!(box_stats(&[], WhiskerRule::Tukey).is_none());
    }

    /// scipy.stats.probplot positions for n = 3: 1 − 0.5^(1/3), 0.5, 0.5^(1/3); the
    /// normal quantiles are symmetric (≈ ±0.8193, not cross-checked with scipy here).
    #[test]
    fn qq_positions_and_line() {
        let m = plot_positions(3);
        let last = 0.5f64.powf(1.0 / 3.0);
        assert!(close(m[0], 1.0 - last, 1e-15) && close(m[1], 0.5, 1e-15) && m[2] == last);
        let q = qq_points(&[1.0, 2.0, 3.0]);
        assert!(close(q[0].0, -q[2].0, 1e-12) && q[1].0.abs() < 1e-12);
        assert!((q[2].0 - 0.8193).abs() < 1e-3, "{}", q[2].0);
        // Quartiles of [−1, 1] are ∓0.5: slope 0.5/z₀.₇₅, intercept 0.
        let (b, a) = qq_line(&[-1.0, 1.0]).unwrap();
        assert!(close(b, 0.5 / normal_quantile(0.75), 1e-12) && a.abs() < 1e-12);
    }

    #[test]
    fn jitter_is_deterministic_and_bounded() {
        let a: Vec<f64> = (0..1000).map(|i| jitter(7, i)).collect();
        let b: Vec<f64> = (0..1000).map(|i| jitter(7, i)).collect();
        assert_eq!(a, b);
        assert!(a.iter().all(|v| (-0.5..0.5).contains(v)));
        assert!((mean(&a)).abs() < 0.05);
        assert_ne!(jitter(7, 0), jitter(8, 0));
    }
}
