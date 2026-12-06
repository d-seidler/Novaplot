//! Outlier tests (STA-10): Grubbs, Dixon's Q, Tukey fences, modified z-score and the
//! generalized ESD procedure of Rosner.
//!
//! NaN and ±∞ are skipped; every index in a result refers to the position in the input
//! slice, so the caller can mark or mask the original rows.

use super::{QuantileType, StatsError, TestResult, central_moments, check_alpha, quantile_sorted};
use crate::fit::{student_t_quantile, student_t_sf};

/// Finite values with their input positions.
fn finite_indexed(data: &[f64]) -> Vec<(usize, f64)> {
    data.iter()
        .copied()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .collect()
}

fn too_few(needed: usize, got: usize) -> Result<(), StatsError> {
    if got < needed {
        Err(StatsError::TooFewValues { needed, got })
    } else {
        Ok(())
    }
}

/// Which extreme a Grubbs test looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrubbsSide {
    /// The value farthest from the mean, either side (two-sided test).
    #[default]
    TwoSided,
    /// The largest value (one-sided).
    Max,
    /// The smallest value (one-sided).
    Min,
}

/// Result of one Grubbs test, from [`grubbs`] and [`grubbs_iterative`].
#[derive(Clone, Debug, PartialEq)]
pub struct GrubbsResult {
    /// `G = |x − x̄| / s` of the suspect value, its p-value and the decision.
    pub test: TestResult,
    /// Critical value of G at the test's α.
    pub critical: f64,
    /// Position of the suspect value in the input.
    pub index: usize,
    /// The suspect value.
    pub value: f64,
    /// Sample size the test was run on.
    pub n: usize,
}

/// Grubbs' test for a single outlier (ESD test), as in NIST/SEMATECH e-Handbook §1.3.5.17
/// and R `outliers::grubbs.test(type = 10)`. Needs n ≥ 3.
///
/// `G = max |xᵢ − x̄| / s` (s with `n − 1`). The critical value is
/// `(n − 1)/√n · √(t² / (n − 2 + t²))` with `t` the upper `α/(2n)` (two-sided) or `α/n`
/// (one-sided) quantile of Student's t with `n − 2` degrees of freedom; the p-value is the
/// matching Bonferroni bound `min(1, 2n · P(T > t_G))` (one-sided: `n · P(T > t_G)`).
pub fn grubbs(data: &[f64], side: GrubbsSide, alpha: f64) -> Result<GrubbsResult, StatsError> {
    check_alpha(alpha)?;
    grubbs_indexed(&finite_indexed(data), side, alpha)
}

fn grubbs_indexed(
    x: &[(usize, f64)],
    side: GrubbsSide,
    alpha: f64,
) -> Result<GrubbsResult, StatsError> {
    let n = x.len();
    too_few(3, n)?;
    let values: Vec<f64> = x.iter().map(|p| p.1).collect();
    let mo = central_moments(&values);
    let (mean, sd) = (mo.mean, mo.sd_sample(n));
    let nf = n as f64;
    if sd == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let score = |v: f64| match side {
        GrubbsSide::TwoSided => (v - mean).abs(),
        GrubbsSide::Max => v - mean,
        GrubbsSide::Min => mean - v,
    };
    let &(index, value) = x
        .iter()
        .max_by(|a, b| score(a.1).total_cmp(&score(b.1)))
        .expect("n ≥ 3");
    let g = score(value) / sd;
    let sides = if side == GrubbsSide::TwoSided {
        2.0
    } else {
        1.0
    };
    let df = nf - 2.0;
    let t = -student_t_quantile(alpha / (sides * nf), df);
    let critical = (nf - 1.0) / nf.sqrt() * (t * t / (df + t * t)).sqrt();
    let denom = (nf - 1.0) * (nf - 1.0) - nf * g * g;
    let p = if g <= 0.0 {
        1.0
    } else if denom <= 0.0 {
        0.0
    } else {
        let tg = (nf * df * g * g / denom).sqrt();
        let sf = student_t_sf(tg, df);
        (sides * nf * sf).min(1.0)
    };
    Ok(GrubbsResult {
        test: TestResult {
            statistic: g,
            p_value: p,
            alpha,
            reject: g > critical,
        },
        critical,
        index,
        value,
        n,
    })
}

/// Repeated Grubbs test: removes the suspect value while it is significant and the sample
/// keeps at least 3 values. Returns the significant steps in removal order (empty if there
/// is no outlier). Masking can hide several outliers; prefer [`generalized_esd`] when more
/// than one is expected.
pub fn grubbs_iterative(
    data: &[f64],
    side: GrubbsSide,
    alpha: f64,
) -> Result<Vec<GrubbsResult>, StatsError> {
    check_alpha(alpha)?;
    let mut x = finite_indexed(data);
    let mut found = Vec::new();
    loop {
        let r = match grubbs_indexed(&x, side, alpha) {
            Ok(r) => r,
            // The first test reports bad input; later ones just stop.
            Err(e) if found.is_empty() => return Err(e),
            Err(_) => break,
        };
        if !r.test.reject {
            break;
        }
        x.retain(|p| p.0 != r.index);
        found.push(r);
    }
    Ok(found)
}

/// One step of [`generalized_esd`].
#[derive(Clone, Debug, PartialEq)]
pub struct EsdStep {
    /// Test statistic `Rᵢ = max |x − x̄| / s` of the remaining sample.
    pub r: f64,
    /// Critical value `λᵢ`.
    pub critical: f64,
    /// Position of the value removed in this step.
    pub index: usize,
    /// The value removed in this step.
    pub value: f64,
}

/// Result of [`generalized_esd`].
#[derive(Clone, Debug, PartialEq)]
pub struct EsdResult {
    /// All computed steps (up to the requested maximum number of outliers).
    pub steps: Vec<EsdStep>,
    /// Number of outliers: the largest `i` with `Rᵢ > λᵢ`.
    pub n_outliers: usize,
    /// Positions of the outliers (the values of the first `n_outliers` steps).
    pub outliers: Vec<usize>,
}

/// Generalized extreme Studentized deviate test for up to `max_outliers` outliers (Rosner
/// 1983; NIST/SEMATECH e-Handbook §1.3.5.17.3).
///
/// Step `i` removes the value farthest from the mean; `λᵢ = (n − i) t / √((n − i − 1 + t²)
/// (n − i + 1))` with `t` the `1 − α/(2(n − i + 1))` quantile of Student's t with
/// `n − i − 1` degrees of freedom. Needs `1 ≤ max_outliers ≤ n − 2`. Stops early if the
/// remaining values are all equal.
pub fn generalized_esd(
    data: &[f64],
    max_outliers: usize,
    alpha: f64,
) -> Result<EsdResult, StatsError> {
    check_alpha(alpha)?;
    let mut x = finite_indexed(data);
    let n = x.len();
    too_few(3, n)?;
    if max_outliers == 0 || max_outliers > n - 2 {
        return Err(StatsError::InvalidParameter(format!(
            "maximum number of outliers must be between 1 and n − 2 = {}, got {max_outliers}",
            n - 2
        )));
    }
    let mut steps = Vec::with_capacity(max_outliers);
    let mut n_outliers = 0;
    for i in 1..=max_outliers {
        let values: Vec<f64> = x.iter().map(|p| p.1).collect();
        let mo = central_moments(&values);
        let (mean, sd) = (mo.mean, mo.sd_sample(values.len()));
        if sd == 0.0 {
            if i == 1 {
                return Err(StatsError::ConstantData);
            }
            break;
        }
        let (pos, &(index, value)) = x
            .iter()
            .enumerate()
            .max_by(|a, b| (a.1.1 - mean).abs().total_cmp(&(b.1.1 - mean).abs()))
            .expect("non-empty");
        let nf = n as f64;
        let fi = i as f64;
        let df = nf - fi - 1.0;
        let t = -student_t_quantile(alpha / (2.0 * (nf - fi + 1.0)), df);
        let critical = (nf - fi) * t / ((df + t * t) * (nf - fi + 1.0)).sqrt();
        let r = (value - mean).abs() / sd;
        if r > critical {
            n_outliers = i;
        }
        steps.push(EsdStep {
            r,
            critical,
            index,
            value,
        });
        x.remove(pos);
    }
    Ok(EsdResult {
        outliers: steps[..n_outliers].iter().map(|s| s.index).collect(),
        steps,
        n_outliers,
    })
}

/// Confidence level of [`dixon_q`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DixonLevel {
    /// 90 % (α = 0.10).
    P90,
    /// 95 % (α = 0.05).
    #[default]
    P95,
    /// 99 % (α = 0.01).
    P99,
}

/// Result of [`dixon_q`].
#[derive(Clone, Debug, PartialEq)]
pub struct DixonResult {
    /// `Q` of the smallest value, `(x₂ − x₁) / (xₙ − x₁)`.
    pub q_low: f64,
    /// `Q` of the largest value, `(xₙ − xₙ₋₁) / (xₙ − x₁)`.
    pub q_high: f64,
    /// Tabulated critical value of Q for n and the level.
    pub critical: f64,
    /// Position of the outlier (the extreme with the larger Q, if it exceeds the critical
    /// value), else `None`.
    pub outlier: Option<usize>,
}

/// Critical values of Dixon's `r₁₀` (two-sided) for n = 3 … 30 at 90/95/99 % confidence,
/// Rorabacher (1991), Anal. Chem. 63, 139, Table II.
const DIXON_R10: [[f64; 3]; 28] = [
    [0.941, 0.970, 0.994],
    [0.765, 0.829, 0.926],
    [0.642, 0.710, 0.821],
    [0.560, 0.625, 0.740],
    [0.507, 0.568, 0.680],
    [0.468, 0.526, 0.634],
    [0.437, 0.493, 0.598],
    [0.412, 0.466, 0.568],
    [0.392, 0.444, 0.542],
    [0.376, 0.426, 0.522],
    [0.361, 0.410, 0.503],
    [0.349, 0.396, 0.488],
    [0.338, 0.384, 0.475],
    [0.329, 0.374, 0.463],
    [0.320, 0.365, 0.452],
    [0.313, 0.356, 0.442],
    [0.306, 0.349, 0.433],
    [0.300, 0.342, 0.425],
    [0.295, 0.337, 0.418],
    [0.290, 0.331, 0.411],
    [0.285, 0.326, 0.404],
    [0.281, 0.321, 0.399],
    [0.277, 0.317, 0.393],
    [0.273, 0.312, 0.388],
    [0.269, 0.308, 0.384],
    [0.266, 0.305, 0.380],
    [0.263, 0.301, 0.376],
    [0.260, 0.298, 0.372],
];

/// Dixon's Q test (ratio `r₁₀`, gap / range) for one outlier at either end, for 3 ≤ n ≤ 30,
/// with the critical values of Rorabacher (1991). There is no p-value, only the table
/// decision.
pub fn dixon_q(data: &[f64], level: DixonLevel) -> Result<DixonResult, StatsError> {
    let mut x = finite_indexed(data);
    let n = x.len();
    too_few(3, n)?;
    if n > 30 {
        return Err(StatsError::TooManyValues { max: 30, got: n });
    }
    x.sort_by(|a, b| a.1.total_cmp(&b.1));
    let range = x[n - 1].1 - x[0].1;
    if range == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let q_low = (x[1].1 - x[0].1) / range;
    let q_high = (x[n - 1].1 - x[n - 2].1) / range;
    let critical = DIXON_R10[n - 3][level as usize];
    let (q, index) = if q_high >= q_low {
        (q_high, x[n - 1].0)
    } else {
        (q_low, x[0].0)
    };
    Ok(DixonResult {
        q_low,
        q_high,
        critical,
        outlier: (q > critical).then_some(index),
    })
}

/// Result of [`tukey_fences`].
#[derive(Clone, Debug, PartialEq)]
pub struct TukeyFences {
    /// First quartile.
    pub q1: f64,
    /// Third quartile.
    pub q3: f64,
    /// Interquartile range `q3 − q1`.
    pub iqr: f64,
    /// Lower fence `q1 − k·IQR`.
    pub lower: f64,
    /// Upper fence `q3 + k·IQR`.
    pub upper: f64,
    /// Positions of the values outside the fences, in input order.
    pub outliers: Vec<usize>,
}

/// Tukey's fences: values below `q1 − k·IQR` or above `q3 + k·IQR` are outliers (`k = 1.5`
/// for box-plot outliers, 3 for "far out"). Quartiles of type `quantile` (R type 7 is
/// NumPy's and R's default). Needs at least one finite value.
pub fn tukey_fences(
    data: &[f64],
    k: f64,
    quantile: QuantileType,
) -> Result<TukeyFences, StatsError> {
    if !(k >= 0.0 && k.is_finite()) {
        return Err(StatsError::InvalidParameter(format!(
            "fence factor k must be ≥ 0, got {k}"
        )));
    }
    let x = finite_indexed(data);
    too_few(1, x.len())?;
    let mut sorted: Vec<f64> = x.iter().map(|p| p.1).collect();
    sorted.sort_unstable_by(f64::total_cmp);
    let q1 = quantile_sorted(&sorted, 0.25, quantile);
    let q3 = quantile_sorted(&sorted, 0.75, quantile);
    let iqr = q3 - q1;
    let (lower, upper) = (q1 - k * iqr, q3 + k * iqr);
    Ok(TukeyFences {
        q1,
        q3,
        iqr,
        lower,
        upper,
        outliers: x
            .iter()
            .filter(|p| p.1 < lower || p.1 > upper)
            .map(|p| p.0)
            .collect(),
    })
}

/// Result of [`modified_z_score`].
#[derive(Clone, Debug, PartialEq)]
pub struct ModifiedZResult {
    /// Median of the finite values.
    pub median: f64,
    /// Median absolute deviation from the median (unscaled).
    pub mad: f64,
    /// `Mᵢ = 0.6745 (xᵢ − median) / MAD` for every input value (NaN for NaN/±∞ input).
    pub scores: Vec<f64>,
    /// Positions with `|Mᵢ| > threshold`.
    pub outliers: Vec<usize>,
}

/// Modified z-scores of Iglewicz & Hoaglin (1993), `Mᵢ = 0.6745 (xᵢ − x̃) / MAD`; values with
/// `|Mᵢ| > threshold` (3.5 recommended) are outliers. Fails if the MAD is 0 (more than half
/// of the values are equal).
pub fn modified_z_score(data: &[f64], threshold: f64) -> Result<ModifiedZResult, StatsError> {
    if threshold.is_nan() || threshold <= 0.0 {
        return Err(StatsError::InvalidParameter(format!(
            "threshold must be positive, got {threshold}"
        )));
    }
    let mut sorted: Vec<f64> = data.iter().copied().filter(|v| v.is_finite()).collect();
    too_few(1, sorted.len())?;
    sorted.sort_unstable_by(f64::total_cmp);
    let median = quantile_sorted(&sorted, 0.5, QuantileType::R7);
    let mut dev: Vec<f64> = sorted.iter().map(|v| (v - median).abs()).collect();
    dev.sort_unstable_by(f64::total_cmp);
    let mad = quantile_sorted(&dev, 0.5, QuantileType::R7);
    if mad == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let scores: Vec<f64> = data
        .iter()
        .map(|&v| {
            if v.is_finite() {
                0.6745 * (v - median) / mad
            } else {
                f64::NAN
            }
        })
        .collect();
    let outliers = scores
        .iter()
        .enumerate()
        .filter(|(_, s)| s.abs() > threshold)
        .map(|(i, _)| i)
        .collect();
    Ok(ModifiedZResult {
        median,
        mad,
        scores,
        outliers,
    })
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    /// Rosner (1983) data as used in the NIST/SEMATECH e-Handbook GESD example.
    const ROSNER: [f64; 54] = [
        -0.25, 0.68, 0.94, 1.15, 1.20, 1.26, 1.26, 1.34, 1.38, 1.43, 1.49, 1.49, 1.55, 1.56, 1.58,
        1.65, 1.69, 1.70, 1.76, 1.77, 1.81, 1.91, 1.94, 1.96, 1.99, 2.06, 2.09, 2.10, 2.14, 2.15,
        2.23, 2.24, 2.26, 2.35, 2.37, 2.40, 2.47, 2.54, 2.62, 2.64, 2.90, 2.92, 2.92, 2.93, 3.21,
        3.26, 3.30, 3.59, 3.68, 4.30, 4.64, 5.34, 5.42, 6.01,
    ];

    #[test]
    fn generalized_esd_nist() {
        // NIST e-Handbook 1.3.5.17.3: R and λ for i = 1 … 10, three outliers.
        let r = generalized_esd(&ROSNER, 10, 0.05).unwrap();
        let want_r = [
            3.118, 2.942, 3.179, 2.810, 2.815, 2.848, 2.279, 2.310, 2.101, 2.067,
        ];
        let want_l = [
            3.158, 3.151, 3.143, 3.136, 3.128, 3.120, 3.111, 3.103, 3.094, 3.085,
        ];
        for (s, (wr, wl)) in r.steps.iter().zip(want_r.iter().zip(want_l)) {
            assert!((s.r - wr).abs() < 1e-3, "R {} vs {wr}", s.r);
            assert!((s.critical - wl).abs() < 1e-3, "λ {} vs {wl}", s.critical);
        }
        assert_eq!(r.n_outliers, 3);
        assert_eq!(r.outliers, vec![53, 52, 51]);
        assert!(generalized_esd(&ROSNER, 53, 0.05).is_err());
        assert!(generalized_esd(&ROSNER, 0, 0.05).is_err());
        assert_eq!(
            generalized_esd(&[1.0, 1.0, 1.0, 1.0], 2, 0.05),
            Err(StatsError::ConstantData)
        );
    }

    #[test]
    fn grubbs_critical_values() {
        // The first GESD step is the two-sided Grubbs test: G = 3.118 < 3.158 (NIST).
        let g = grubbs(&ROSNER, GrubbsSide::TwoSided, 0.05).unwrap();
        assert!((g.test.statistic - 3.118).abs() < 1e-3);
        assert!((g.critical - 3.158).abs() < 1e-3);
        assert!(!g.test.reject && g.test.p_value > 0.05);
        assert_eq!((g.index, g.value), (53, 6.01));
        // Grubbs (1969) / ASTM E178 tables: n = 10: 2.290 (two-sided 5 %), 2.176 (one-sided
        // 5 %); n = 20: 2.709 (two-sided 5 %).
        let x: Vec<f64> = (0..10).map(|i| (i * i) as f64).collect();
        assert!((grubbs(&x, GrubbsSide::TwoSided, 0.05).unwrap().critical - 2.290).abs() < 1e-3);
        assert!((grubbs(&x, GrubbsSide::Max, 0.05).unwrap().critical - 2.176).abs() < 1e-3);
        let x: Vec<f64> = (0..20).map(|i| (i * i) as f64).collect();
        assert!((grubbs(&x, GrubbsSide::TwoSided, 0.05).unwrap().critical - 2.709).abs() < 1e-3);
    }

    #[test]
    fn grubbs_pvalue_and_sides() {
        let x = [2.1, 2.3, 2.2, 2.4, 2.2, 2.3, 2.25, 3.9];
        let g = grubbs(&x, GrubbsSide::TwoSided, 0.05).unwrap();
        assert_eq!(g.index, 7);
        assert!(g.test.reject && g.test.p_value < 0.05);
        let (mean, sd) = {
            let m = x.iter().sum::<f64>() / 8.0;
            let v = x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / 7.0;
            (m, v.sqrt())
        };
        assert_close(g.test.statistic, (3.9 - mean) / sd, 1e-14);
        // The p-value at G = critical is exactly α (both use the same t quantile).
        let n = 8.0;
        let gc = g.critical;
        let t = (n * (n - 2.0) * gc * gc / ((n - 1.0) * (n - 1.0) - n * gc * gc)).sqrt();
        let sf = student_t_sf(t, n - 2.0);
        assert_close(2.0 * n * sf, 0.05, 1e-9);
        // The minimum side picks the smallest value and finds nothing.
        let g = grubbs(&x, GrubbsSide::Min, 0.05).unwrap();
        assert_eq!(g.index, 0);
        assert!(!g.test.reject);
        // Iterative: one outlier, then stop.
        let it = grubbs_iterative(&x, GrubbsSide::TwoSided, 0.05).unwrap();
        assert_eq!(it.len(), 1);
        assert!(grubbs(&[1.0, 2.0], GrubbsSide::TwoSided, 0.05).is_err());
        assert_eq!(
            grubbs(&[5.0, 5.0, 5.0], GrubbsSide::Max, 0.05).unwrap_err(),
            StatsError::ConstantData
        );
    }

    #[test]
    fn dixon_wikipedia_example() {
        // Wikipedia "Dixon's Q test": Q = 0.010/0.022 = 0.455 for 0.167 (n = 10), above the
        // 90 % value 0.412 but below the 95 % value 0.466.
        let x = [
            0.189, 0.167, 0.187, 0.183, 0.186, 0.182, 0.181, 0.184, 0.181, 0.177,
        ];
        let r = dixon_q(&x, DixonLevel::P90).unwrap();
        assert_close(r.q_low, 0.010 / 0.022, 1e-9);
        assert_eq!(r.critical, 0.412);
        assert_eq!(r.outlier, Some(1));
        assert_eq!(dixon_q(&x, DixonLevel::P95).unwrap().outlier, None);
        assert_eq!(
            dixon_q(&[1.0, 2.0, 3.0], DixonLevel::P99).unwrap().critical,
            0.994
        );
        assert!(dixon_q(&[1.0, 2.0], DixonLevel::P95).is_err());
        assert!(dixon_q(&[1.0; 31], DixonLevel::P95).is_err());
        assert_eq!(
            dixon_q(&[1.0; 5], DixonLevel::P95),
            Err(StatsError::ConstantData)
        );
    }

    #[test]
    fn fences_and_modified_z() {
        let x = [1.0, 2.0, f64::NAN, 3.0, 4.0, 100.0];
        let t = tukey_fences(&x, 1.5, QuantileType::R7).unwrap();
        assert_eq!((t.q1, t.q3, t.iqr), (2.0, 4.0, 2.0));
        assert_eq!((t.lower, t.upper), (-1.0, 7.0));
        assert_eq!(t.outliers, vec![5]);
        assert!(tukey_fences(&x, -1.0, QuantileType::R7).is_err());
        assert!(tukey_fences(&[], 1.5, QuantileType::R7).is_err());

        let m = modified_z_score(&x, 3.5).unwrap();
        assert_eq!((m.median, m.mad), (3.0, 1.0));
        assert_close(m.scores[0], -1.349, 1e-12);
        assert!(m.scores[2].is_nan());
        assert_close(m.scores[5], 0.6745 * 97.0, 1e-12);
        assert_eq!(m.outliers, vec![5]);
        assert_eq!(
            modified_z_score(&[1.0, 1.0, 1.0, 5.0], 3.5),
            Err(StatsError::ConstantData)
        );
    }
}
