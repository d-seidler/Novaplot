//! Comparison and residual statistics for fitted curves.

use statrs::distribution::{ContinuousCDF, Normal};

/// AIC differences and normalized evidence weights, in row order. Missing AICs
/// are represented by NaN. Exact zero-error fits have AIC −∞ and share the weight.
pub fn akaike_weights(aic: &[f64]) -> Vec<(f64, f64)> {
    let best = aic.iter().copied().fold(f64::INFINITY, f64::min);
    let delta = |a| {
        if a == f64::INFINITY {
            f64::NAN
        } else if a == best {
            0.0
        } else {
            a - best
        }
    };
    let evidence = |d: f64| (-0.5 * d).exp();
    let total: f64 = aic
        .iter()
        .map(|&a| evidence(delta(a)))
        .filter(|w| w.is_finite())
        .sum();
    aic.iter()
        .map(|&a| {
            let d = delta(a);
            (d, evidence(d) / total)
        })
        .collect()
}

/// Runs test around zero, omitting zero residuals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunsTest {
    /// Number of consecutive groups with the same sign.
    pub runs: usize,
    /// Two-sided p-value. Exact for small samples or when one sign is rare.
    pub p_value: f64,
}

/// Residual tests in the order supplied by the caller.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResidualDiagnostics {
    /// Lag-one Durbin–Watson statistic.
    pub durbin_watson: Option<f64>,
    /// Approximate large-sample screening verdict for Durbin–Watson.
    pub durbin_watson_random: Option<bool>,
    /// Wald–Wolfowitz runs test on residual signs.
    pub runs: Option<RunsTest>,
    /// Shapiro–Wilk normality p-value.
    pub shapiro_wilk_p: Option<f64>,
}

/// Sum of squared successive differences divided by the residual sum of squares.
pub fn durbin_watson(residuals: &[f64]) -> Option<f64> {
    let scale = residuals.iter().map(|r| r.abs()).fold(0.0, f64::max);
    if residuals.len() < 2 || scale == 0.0 {
        return None;
    }
    let squares = residuals.iter().map(|r| (r / scale).powi(2)).sum::<f64>();
    let differences = residuals
        .windows(2)
        .map(|w| (w[1] / scale - w[0] / scale).powi(2))
        .sum::<f64>();
    let d = differences / squares;
    d.is_finite().then_some(d)
}

/// Wald–Wolfowitz test with exact tails for small samples and a continuity-corrected
/// normal approximation otherwise. Returns no test when one sign is absent.
pub fn runs_test(residuals: &[f64]) -> Option<RunsTest> {
    let (mut positive, mut negative, mut runs) = (0, 0, 0);
    let mut previous = None;
    for &r in residuals {
        if !r.is_finite() || r == 0.0 {
            continue;
        }
        let sign = r > 0.0;
        if sign {
            positive += 1;
        } else {
            negative += 1;
        }
        if previous != Some(sign) {
            runs += 1;
            previous = Some(sign);
        }
    }
    if positive == 0 || negative == 0 {
        return None;
    }
    let n = positive + negative;
    let p_value = if n <= 50 || positive.min(negative) <= 10 {
        exact_runs(positive, negative, runs)
    } else {
        let n = n as f64;
        let signs = 2.0 * positive as f64 * negative as f64;
        let mean = 1.0 + signs / n;
        let sd = (signs * (signs - n) / (n * n * (n - 1.0))).sqrt();
        let z = ((runs as f64 - mean).abs() - 0.5).max(0.0) / sd;
        2.0 * Normal::standard().cdf(-z)
    };
    Some(RunsTest { runs, p_value })
}

fn exact_runs(positive: usize, negative: usize, observed: usize) -> f64 {
    fn choose(n: usize, k: usize) -> f64 {
        if k > n {
            return 0.0;
        }
        (0..k.min(n - k)).fold(1.0, |v, j| v * (n - j) as f64 / (j + 1) as f64)
    }
    let (mut lower, mut upper) = (0.0, 0.0);
    for r in 2..=(2 * positive.min(negative) + 1) {
        let k = r / 2;
        let a = choose(positive - 1, k - 1);
        let b = choose(negative - 1, k - 1);
        let count = if r % 2 == 0 {
            2.0 * a * b
        } else {
            choose(positive - 1, k) * b + a * choose(negative - 1, k)
        };
        if r <= observed {
            lower += count;
        }
        if r >= observed {
            upper += count;
        }
    }
    (2.0 * lower.min(upper) / choose(positive + negative, positive)).min(1.0)
}

/// Evaluate the three residual tests on the finite observations. Durbin–Watson uses
/// a large-sample white-noise screen around 2 (approximately 2 ± 1.96·2/√n).
pub fn residual_diagnostics(residuals: &[f64]) -> ResidualDiagnostics {
    let r: Vec<_> = residuals
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect();
    let d = durbin_watson(&r);
    ResidualDiagnostics {
        durbin_watson: d,
        durbin_watson_random: d
            .filter(|_| r.len() >= 20)
            .map(|v| (v - 2.0).abs() <= 3.92 / (r.len() as f64).sqrt()),
        runs: runs_test(&r),
        shapiro_wilk_p: crate::stats::shapiro_wilk(&r, 0.05).ok().map(|t| t.p_value),
    }
}
