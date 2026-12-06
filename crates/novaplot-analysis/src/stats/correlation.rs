//! Correlation tests and matrices (STA-07), following R's `cor.test` conventions.
//!
//! | Function | R |
//! |---|---|
//! | [`cor_test`] | `cor.test(x, y, method = "pearson" \| "spearman" \| "kendall")` |
//! | [`partial_cor_test`] | `ppcor::pcor.test(x, y, z)` |
//! | [`correlation_matrix`] | `cor(m, use = "pairwise.complete.obs" \| "complete.obs")` |
//!
//! Pairs with a NaN or ±∞ in either variable are dropped. The tests return a
//! [`HypothesisTest`] whose estimate is the correlation coefficient (null value 0).

use statrs::distribution::ContinuousCDF;

use super::nonparametric::{ranks, std_normal, summarize};
use super::{Alternative, HypothesisTest, PValues, SampleSummary, StatsError, check_alpha};
use crate::fit::student_t_sf;

/// Correlation coefficient of [`cor_test`] and [`correlation_matrix`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CorMethod {
    /// Pearson's product-moment correlation r.
    #[default]
    Pearson,
    /// Spearman's ρ: Pearson's r of the midranks.
    Spearman,
    /// Kendall's τ_b (adjusted for ties).
    Kendall,
}

/// Options of [`cor_test`] and [`partial_cor_test`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorOptions {
    /// Alternative of the p-value and interval (`Greater`: positive association).
    /// Default two-sided.
    pub alternative: Alternative,
    /// Confidence level of the Fisher-z interval (Pearson), in (0, 1). Default 0.95.
    pub conf_level: f64,
    /// Exact null distribution for Spearman (n ≤ 9) and Kendall (default: n < 50); never
    /// with ties. `None` (default) decides like R.
    pub exact: Option<bool>,
    /// Continuity correction of Kendall's normal approximation (R `continuity`). Default
    /// false.
    pub continuity: bool,
}

impl Default for CorOptions {
    fn default() -> Self {
        Self {
            alternative: Alternative::TwoSided,
            conf_level: 0.95,
            exact: None,
            continuity: false,
        }
    }
}

impl CorOptions {
    /// Options with the given alternative and defaults otherwise.
    pub fn alternative(alternative: Alternative) -> Self {
        Self {
            alternative,
            ..Self::default()
        }
    }
}

/// Pearson's r of two equally long samples (NaN for zero spread).
fn pearson_r(x: &[f64], y: &[f64]) -> f64 {
    let nf = x.len() as f64;
    let mx = x.iter().sum::<f64>() / nf;
    let my = y.iter().sum::<f64>() / nf;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        let (dx, dy) = (a - mx, b - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if sxx == 0.0 || syy == 0.0 {
        return f64::NAN;
    }
    (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0)
}

/// Kendall's τ_b, the score `S = Σ sign(Δx) sign(Δy)` and whether there are ties.
fn kendall_tau(x: &[f64], y: &[f64]) -> (f64, f64, bool) {
    let n = x.len();
    let (mut s, mut tx, mut ty) = (0i64, 0i64, 0i64);
    let sg = |v: f64| (v > 0.0) as i64 - (v < 0.0) as i64;
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (sg(x[i] - x[j]), sg(y[i] - y[j]));
            s += a * b;
            tx += (a == 0) as i64;
            ty += (b == 0) as i64;
        }
    }
    let n0 = (n * (n - 1) / 2) as f64;
    let denom = ((n0 - tx as f64) * (n0 - ty as f64)).sqrt();
    let tau = if denom > 0.0 {
        s as f64 / denom
    } else {
        f64::NAN
    };
    (tau, s as f64, tx > 0 || ty > 0)
}

/// The coefficient alone (NaN when undefined).
fn estimate(x: &[f64], y: &[f64], method: CorMethod) -> f64 {
    if x.len() < 2 {
        return f64::NAN;
    }
    match method {
        CorMethod::Pearson => pearson_r(x, y),
        CorMethod::Spearman => pearson_r(&ranks(x).0, &ranks(y).0),
        CorMethod::Kendall => kendall_tau(x, y).0,
    }
}

/// Number of permutations of `n` elements with `k` inversions, `k = 0 … n(n−1)/2`: the
/// null distribution of Kendall's concordant-pair count `T` times `n!`.
pub(crate) fn kendall_counts(n: usize) -> Vec<f64> {
    let mut c = vec![1.0];
    for m in 2..=n {
        let mut next = vec![0.0; c.len() + m - 1];
        for (k, v) in next.iter_mut().enumerate() {
            let lo = k.saturating_sub(m - 1);
            *v = c[lo..=k.min(c.len() - 1)].iter().sum();
        }
        c = next;
    }
    c
}

/// Number of permutations `p` of `1 … n` with `Σ (i − pᵢ)² = s`, `s = 0 … (n³ − n)/3`:
/// the null distribution of Spearman's `S` times `n!` (enumerated, for small n).
pub(crate) fn spearman_counts(n: usize) -> Vec<f64> {
    let mut c = vec![0.0; (n * n * n - n) / 3 + 1];
    let mut p: Vec<usize> = (0..n).collect();
    let s = |p: &[usize]| {
        p.iter()
            .enumerate()
            .map(|(i, &v)| (i as i64 - v as i64).pow(2) as usize)
            .sum::<usize>()
    };
    c[s(&p)] += 1.0;
    // Heap's algorithm (iterative).
    let mut st = vec![0usize; n];
    let mut i = 1;
    while i < n {
        if st[i] < i {
            if i % 2 == 0 {
                p.swap(0, i);
            } else {
                p.swap(st[i], i);
            }
            c[s(&p)] += 1.0;
            st[i] += 1;
            i = 1;
        } else {
            st[i] = 0;
            i += 1;
        }
    }
    c
}

/// `P(X ≤ q)` and `P(X ≥ q)` of a distribution given by counts on `0, 1, …`.
fn tails(c: &[f64], q: usize) -> (f64, f64) {
    let total: f64 = c.iter().sum();
    let q = q.min(c.len() - 1);
    (
        c[..=q].iter().sum::<f64>() / total,
        c[q..].iter().sum::<f64>() / total,
    )
}

fn normal_tails(z: f64) -> PValues {
    let nd = std_normal();
    let (less, greater) = (nd.cdf(z), nd.sf(z));
    PValues {
        two_sided: (2.0 * less.min(greater)).min(1.0),
        less,
        greater,
    }
}

fn t_tails(t: f64, df: f64) -> PValues {
    let (less, greater) = (student_t_sf(-t, df), student_t_sf(t, df));
    PValues {
        two_sided: (2.0 * less.min(greater)).min(1.0),
        less,
        greater,
    }
}

/// Fisher-z interval of a correlation `r` with standard error `1/√(n_eff)`.
fn fisher_ci(r: f64, n_eff: f64, opts: &CorOptions) -> Option<(f64, f64)> {
    if n_eff <= 0.0 {
        return None;
    }
    let z = r.atanh();
    let sigma = 1.0 / n_eff.sqrt();
    let nd = std_normal();
    let c = opts.conf_level;
    let (lo, hi) = match opts.alternative {
        Alternative::TwoSided => {
            let h = sigma * nd.inverse_cdf((1.0 + c) / 2.0);
            (z - h, z + h)
        }
        Alternative::Less => (f64::NEG_INFINITY, z + sigma * nd.inverse_cdf(c)),
        Alternative::Greater => (z - sigma * nd.inverse_cdf(c), f64::INFINITY),
    };
    Some((lo.tanh(), hi.tanh()))
}

#[allow(clippy::too_many_arguments)]
fn cor_result(
    method: &'static str,
    statistic: f64,
    df: Vec<f64>,
    p_values: PValues,
    estimate: f64,
    conf_int: Option<(f64, f64)>,
    samples: Vec<SampleSummary>,
    opts: &CorOptions,
) -> HypothesisTest {
    HypothesisTest {
        method,
        statistic,
        df,
        p_values,
        alternative: opts.alternative,
        p_value: p_values.get(opts.alternative),
        null_value: 0.0,
        estimate,
        conf_level: opts.conf_level,
        conf_int,
        effect_size: None,
        samples,
        counts: Vec::new(),
    }
}

fn check_conf(conf: f64) -> Result<(), StatsError> {
    check_alpha(conf).map_err(|_| {
        StatsError::InvalidParameter(format!("confidence level must be in (0, 1), got {conf}"))
    })
}

/// Complete cases of several equally long columns.
fn complete_rows(cols: &[&[f64]]) -> Result<(Vec<Vec<f64>>, usize), StatsError> {
    let len = cols[0].len();
    if let Some(c) = cols.iter().find(|c| c.len() != len) {
        return Err(StatsError::LengthMismatch { a: len, b: c.len() });
    }
    let keep: Vec<usize> = (0..len)
        .filter(|&i| cols.iter().all(|c| c[i].is_finite()))
        .collect();
    let out = cols
        .iter()
        .map(|c| keep.iter().map(|&i| c[i]).collect())
        .collect();
    Ok((out, len - keep.len()))
}

/// Correlation test of `x` and `y`, like R `cor.test(x, y, method = …)`.
///
/// - **Pearson:** `t = r √((n − 2)/(1 − r²))` with `n − 2` degrees of freedom; Fisher-z
///   interval `tanh(atanh r ± z_q/√(n − 3))` (needs n ≥ 4, otherwise `None`).
/// - **Spearman:** ρ = Pearson's r of the midranks; statistic `S = (n³ − n)(1 − ρ)/6`.
///   Exact p-values (all `n!` permutations enumerated) for n ≤ 9 without ties, otherwise
///   the t approximation `ρ √((n − 2)/(1 − ρ²))`. (R also uses an exact/Edgeworth
///   series up to n = 1289 without ties; the p-values differ slightly for 10 ≤ n < 1290.)
/// - **Kendall:** τ_b; exact distribution of the concordant-pair count `T` for n < 50
///   without ties, otherwise `z = S/√Var(S)` with R's tie-corrected variance (and optional
///   continuity correction `|S| − 1`).
///
/// Needs 3 complete pairs (2 for Kendall) with spread in both variables.
pub fn cor_test(
    x: &[f64],
    y: &[f64],
    method: CorMethod,
    opts: &CorOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts.conf_level)?;
    let (cols, missing) = complete_rows(&[x, y])?;
    let (x, y) = (&cols[0], &cols[1]);
    let n = x.len();
    let needed = if method == CorMethod::Kendall { 2 } else { 3 };
    if n < needed {
        return Err(StatsError::TooFewValues { needed, got: n });
    }
    let samples = vec![summarize(x, missing), summarize(y, missing)];
    let nf = n as f64;
    match method {
        CorMethod::Pearson => {
            let r = pearson_r(x, y);
            if r.is_nan() {
                return Err(StatsError::ConstantData);
            }
            let df = nf - 2.0;
            let t = r * (df / (1.0 - r * r)).sqrt();
            Ok(cor_result(
                "Pearson's product-moment correlation",
                t,
                vec![df],
                t_tails(t, df),
                r,
                if n > 3 {
                    fisher_ci(r, nf - 3.0, opts)
                } else {
                    None
                },
                samples,
                opts,
            ))
        }
        CorMethod::Spearman => {
            let (rx, tx) = ranks(x);
            let (ry, ty) = ranks(y);
            let rho = pearson_r(&rx, &ry);
            if rho.is_nan() {
                return Err(StatsError::ConstantData);
            }
            let den = (nf * nf * nf - nf) / 6.0;
            let q = den * (1.0 - rho);
            let ties = !tx.is_empty() || !ty.is_empty();
            let exact = opts.exact.unwrap_or(true) && n <= 9 && !ties;
            let p_values = if exact {
                let (lower, upper) = tails(&spearman_counts(n), q.round() as usize);
                let two = if q > den { upper } else { lower };
                PValues {
                    two_sided: (2.0 * two).min(1.0),
                    less: upper,
                    greater: lower,
                }
            } else {
                t_tails(rho * ((nf - 2.0) / (1.0 - rho * rho)).sqrt(), nf - 2.0)
            };
            Ok(cor_result(
                "Spearman's rank correlation rho",
                q,
                Vec::new(),
                p_values,
                rho,
                None,
                samples,
                opts,
            ))
        }
        CorMethod::Kendall => {
            let (tau, s, ties) = kendall_tau(x, y);
            if tau.is_nan() {
                return Err(StatsError::ConstantData);
            }
            let n0 = nf * (nf - 1.0) / 2.0;
            let exact = opts.exact.unwrap_or(n < 50) && !ties;
            let (statistic, p_values) = if exact {
                // T = number of concordant pairs.
                let t = ((s + n0) / 2.0).round();
                let c = kendall_counts(n);
                let (lower, _) = tails(&c, t as usize);
                let upper = if t >= 1.0 {
                    1.0 - tails(&c, t as usize - 1).0
                } else {
                    1.0
                };
                let two = if t > n0 / 2.0 { upper } else { lower };
                (
                    t,
                    PValues {
                        two_sided: (2.0 * two).min(1.0),
                        less: lower,
                        greater: upper,
                    },
                )
            } else {
                let tie_sizes = |v: &[f64]| -> Vec<f64> {
                    ranks(v).1.iter().map(|&t| t as f64).collect::<Vec<_>>()
                };
                let (xt, yt) = (tie_sizes(x), tie_sizes(y));
                let sum = |t: &[f64], f: &dyn Fn(f64) -> f64| t.iter().map(|&v| f(v)).sum::<f64>();
                let v0 = nf * (nf - 1.0) * (2.0 * nf + 5.0);
                let vt = sum(&xt, &|t| t * (t - 1.0) * (2.0 * t + 5.0));
                let vu = sum(&yt, &|t| t * (t - 1.0) * (2.0 * t + 5.0));
                let v1 = sum(&xt, &|t| t * (t - 1.0)) * sum(&yt, &|t| t * (t - 1.0));
                let v2 = sum(&xt, &|t| t * (t - 1.0) * (t - 2.0))
                    * sum(&yt, &|t| t * (t - 1.0) * (t - 2.0));
                let var = (v0 - vt - vu) / 18.0
                    + v1 / (2.0 * nf * (nf - 1.0))
                    + v2 / (9.0 * nf * (nf - 1.0) * (nf - 2.0));
                let s = if opts.continuity {
                    s.signum() * (s.abs() - 1.0)
                } else {
                    s
                };
                let z = s / var.sqrt();
                (z, normal_tails(z))
            };
            Ok(cor_result(
                "Kendall's rank correlation tau",
                statistic,
                Vec::new(),
                p_values,
                tau,
                None,
                samples,
                opts,
            ))
        }
    }
}

/// Residuals of `v` after least squares on an intercept and the orthonormal basis `q`.
fn residualize(v: &[f64], q: &[Vec<f64>]) -> Vec<f64> {
    let mut r = v.to_vec();
    for b in q {
        let d: f64 = r.iter().zip(b).map(|(a, b)| a * b).sum();
        r.iter_mut().zip(b).for_each(|(a, b)| *a -= d * b);
    }
    r
}

/// Partial correlation of `x` and `y` controlling for the variables `controls`, like
/// `ppcor::pcor.test(x, y, z, method)`: the correlation of the residuals of `x` and `y`
/// after least squares on an intercept and the controls (for Spearman, of the ranks).
///
/// `t = r √((n − 2 − k)/(1 − r²))` with `n − 2 − k` degrees of freedom for `k` controls;
/// the interval is the Fisher-z interval with `n − 3 − k` (`None` if that is not
/// positive). Rows with a NaN or ±∞ in any variable are dropped. Kendall is not supported
/// (`InvalidParameter`). Needs `k + 3` complete rows and controls that are not collinear.
pub fn partial_cor_test(
    x: &[f64],
    y: &[f64],
    controls: &[&[f64]],
    method: CorMethod,
    opts: &CorOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts.conf_level)?;
    let name = match method {
        CorMethod::Pearson => "Partial correlation (Pearson)",
        CorMethod::Spearman => "Partial correlation (Spearman)",
        CorMethod::Kendall => {
            return Err(StatsError::InvalidParameter(
                "partial correlation supports Pearson and Spearman only".into(),
            ));
        }
    };
    let mut all: Vec<&[f64]> = vec![x, y];
    all.extend_from_slice(controls);
    let (mut cols, missing) = complete_rows(&all)?;
    let n = cols[0].len();
    let k = controls.len();
    if n < k + 3 {
        return Err(StatsError::TooFewValues {
            needed: k + 3,
            got: n,
        });
    }
    let samples = vec![summarize(&cols[0], missing), summarize(&cols[1], missing)];
    if method == CorMethod::Spearman {
        for c in &mut cols {
            *c = ranks(c).0;
        }
    }
    // Orthonormal basis of [1, z₁, …, z_k] by modified Gram–Schmidt.
    let nf = n as f64;
    let mut basis: Vec<Vec<f64>> = vec![vec![1.0 / nf.sqrt(); n]];
    for z in &cols[2..] {
        let mut v = residualize(z, &basis);
        let norm = v.iter().map(|a| a * a).sum::<f64>().sqrt();
        let scale = z.iter().map(|a| a * a).sum::<f64>().sqrt();
        if norm.is_nan() || norm <= 1e-12 * scale {
            return Err(StatsError::InvalidParameter(
                "control variables are constant or collinear".into(),
            ));
        }
        v.iter_mut().for_each(|a| *a /= norm);
        basis.push(v);
    }
    let ex = residualize(&cols[0], &basis);
    let ey = residualize(&cols[1], &basis);
    let r = pearson_r(&ex, &ey);
    if r.is_nan() {
        return Err(StatsError::ConstantData);
    }
    let df = nf - 2.0 - k as f64;
    let t = r * (df / (1.0 - r * r)).sqrt();
    Ok(cor_result(
        name,
        t,
        vec![df],
        t_tails(t, df),
        r,
        fisher_ci(r, df - 1.0, opts),
        samples,
        opts,
    ))
}

/// How [`correlation_matrix`] handles NaN and ±∞.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NanPolicy {
    /// Each pair of columns uses the rows complete in both (R
    /// `use = "pairwise.complete.obs"`).
    #[default]
    Pairwise,
    /// All pairs use only the rows complete in every column (R `use = "complete.obs"`).
    Complete,
}

/// Result of [`correlation_matrix`]: symmetric `k × k` matrices.
#[derive(Clone, Debug, PartialEq)]
pub struct CorrelationMatrix {
    /// The coefficient used.
    pub method: CorMethod,
    /// Correlation coefficients (1 on the diagonal; NaN where undefined).
    pub r: Vec<Vec<f64>>,
    /// Two-sided p-values of [`cor_test`] with default options (NaN on the diagonal and
    /// where the test is undefined).
    pub p_value: Vec<Vec<f64>>,
    /// Number of rows used for each pair.
    pub n: Vec<Vec<usize>>,
}

/// Correlation matrix of `columns` with p-values. Columns may differ in length; rows a
/// column does not reach count as missing.
pub fn correlation_matrix(
    columns: &[&[f64]],
    method: CorMethod,
    policy: NanPolicy,
) -> CorrelationMatrix {
    let k = columns.len();
    let rows = columns.iter().map(|c| c.len()).max().unwrap_or(0);
    let at = |c: usize, i: usize| columns[c].get(i).copied().unwrap_or(f64::NAN);
    let complete: Vec<bool> = (0..rows)
        .map(|i| (0..k).all(|c| at(c, i).is_finite()))
        .collect();
    let mut r = vec![vec![f64::NAN; k]; k];
    let mut p = vec![vec![f64::NAN; k]; k];
    let mut n = vec![vec![0; k]; k];
    for a in 0..k {
        for b in a..k {
            let (xs, ys): (Vec<f64>, Vec<f64>) = (0..rows)
                .filter(|&i| match policy {
                    NanPolicy::Pairwise => at(a, i).is_finite() && at(b, i).is_finite(),
                    NanPolicy::Complete => complete[i],
                })
                .map(|i| (at(a, i), at(b, i)))
                .unzip();
            let est = estimate(&xs, &ys, method);
            let pv = if a == b {
                f64::NAN
            } else {
                cor_test(&xs, &ys, method, &CorOptions::default()).map_or(f64::NAN, |t| t.p_value)
            };
            for (i, j) in [(a, b), (b, a)] {
                r[i][j] = if a == b && !est.is_nan() { 1.0 } else { est };
                p[i][j] = pv;
                n[i][j] = xs.len();
            }
        }
    }
    CorrelationMatrix {
        method,
        r,
        p_value: p,
        n,
    }
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    /// Checks `got` against a value as R prints it: equal after rounding to the printed
    /// digits (half a unit in the last printed place).
    fn printed(got: f64, want: &str) {
        let (mantissa, exp) = match want.split_once('e') {
            Some((m, e)) => (m, e.parse::<i32>().unwrap()),
            None => (want, 0),
        };
        let decimals = mantissa.split_once('.').map_or(0, |(_, d)| d.len()) as i32;
        let tol = 0.5 * 10f64.powi(exp - decimals) * (1.0 + 1e-9);
        let value: f64 = want.parse().unwrap();
        assert!(
            (got - value).abs() <= tol,
            "got {got}, R prints {want} (tol {tol})"
        );
    }

    // R ?cor.test: Hollander & Wolfe (1973), p. 187f., aortic valve / heart data.
    const X: [f64; 9] = [44.4, 45.9, 41.9, 53.3, 44.7, 44.1, 50.7, 45.2, 60.1];
    const Y: [f64; 9] = [2.6, 3.1, 2.5, 5.0, 3.6, 4.0, 5.2, 2.8, 3.8];

    #[test]
    fn pearson_hollander_wolfe() {
        // R: cor.test(x, y)
        //   t = 1.8411, df = 7, p-value = 0.1082
        //   95 percent confidence interval: -0.1497426  0.8955795
        //   cor 0.5711816
        let r = cor_test(&X, &Y, CorMethod::Pearson, &CorOptions::default()).unwrap();
        printed(r.statistic, "1.8411");
        assert_eq!(r.df, vec![7.0]);
        printed(r.p_value, "0.1082");
        printed(r.estimate, "0.5711816");
        let ci = r.conf_int.unwrap();
        printed(ci.0, "-0.1497426");
        printed(ci.1, "0.8955795");
    }

    #[test]
    fn kendall_hollander_wolfe() {
        // R: cor.test(x, y, method = "kendall", alternative = "greater")
        //   T = 26, p-value = 0.05972, tau 0.4444444
        let o = CorOptions::alternative(Alternative::Greater);
        let r = cor_test(&X, &Y, CorMethod::Kendall, &o).unwrap();
        assert_eq!(r.statistic, 26.0);
        printed(r.p_value, "0.05972");
        printed(r.estimate, "0.4444444");
        // R: … exact = FALSE: z = 1.6681, p-value = 0.04765 (S = 16, Var S = 9·8·23/18).
        let o = CorOptions {
            exact: Some(false),
            ..o
        };
        let r = cor_test(&X, &Y, CorMethod::Kendall, &o).unwrap();
        printed(r.statistic, "1.6681");
        printed(r.p_value, "0.04765");
        assert_close(r.statistic, 16.0 / 92.0f64.sqrt(), 1e-12);
    }

    #[test]
    fn spearman_hollander_wolfe() {
        // R: cor.test(x, y, method = "spearman", alternative = "greater")
        //   S = 48, p-value = 0.0484, rho 0.6
        let o = CorOptions::alternative(Alternative::Greater);
        let r = cor_test(&X, &Y, CorMethod::Spearman, &o).unwrap();
        assert_close(r.statistic, 48.0, 1e-9);
        printed(r.p_value, "0.0484");
        assert_close(r.estimate, 0.6, 1e-12);
        // t approximation by formula.
        let o = CorOptions {
            exact: Some(false),
            ..o
        };
        let r = cor_test(&X, &Y, CorMethod::Spearman, &o).unwrap();
        let t = 0.6 * (7.0f64 / 0.64).sqrt();
        assert_close(r.p_value, student_t_sf(t, 7.0), 1e-12);
    }

    #[test]
    fn exact_distributions_small_n() {
        // By hand: inversions of the permutations of 3 elements: 0, 1, 1, 2, 2, 3; of 4
        // elements the Mahonian numbers 1, 3, 5, 6, 5, 3, 1.
        assert_eq!(kendall_counts(3), vec![1.0, 2.0, 2.0, 1.0]);
        assert_eq!(kendall_counts(4), vec![1.0, 3.0, 5.0, 6.0, 5.0, 3.0, 1.0]);
        // By hand: Σd² of the 6 permutations of 3: 0, 2, 2, 6, 6, 8.
        let c = spearman_counts(3);
        assert_eq!(c.len(), 9);
        assert_eq!(
            (c[0], c[2], c[6], c[8], c.iter().sum::<f64>()),
            (1.0, 2.0, 2.0, 1.0, 6.0)
        );
        // n = 4: S = 0 (identity), 2 (3 adjacent swaps), 4 (2143), 6 (4 three-cycles of
        // neighbours), …, symmetric about 10; total 24.
        let c = spearman_counts(4);
        let even: Vec<f64> = c.iter().step_by(2).copied().collect();
        assert_eq!(
            even,
            vec![1.0, 3.0, 1.0, 4.0, 2.0, 2.0, 2.0, 4.0, 1.0, 3.0, 1.0]
        );
        // Perfect agreement, n = 3: P(T ≥ 3) = 1/6 (Kendall), P(S ≤ 0) = 1/6 (Spearman).
        let o = CorOptions::alternative(Alternative::Greater);
        let a = [1.0, 2.0, 3.0];
        let r = cor_test(&a, &a, CorMethod::Kendall, &o).unwrap();
        assert_close(r.p_value, 1.0 / 6.0, 1e-12);
        let r = cor_test(&a, &a, CorMethod::Spearman, &o).unwrap();
        assert_close(r.p_value, 1.0 / 6.0, 1e-12);
        assert_close(r.p_values.two_sided, 2.0 / 6.0, 1e-12);
    }

    #[test]
    fn partial_matches_formula() {
        // With one control: r_xy·z = (r_xy − r_xz r_yz) / √((1 − r_xz²)(1 − r_yz²)).
        let z = [1.0, 3.0, 2.0, 5.0, 4.0, 7.0, 6.0, 9.0, 8.0];
        let r = |a: &[f64], b: &[f64]| pearson_r(a, b);
        let (rxy, rxz, ryz) = (r(&X, &Y), r(&X, &z), r(&Y, &z));
        let want = (rxy - rxz * ryz) / ((1.0 - rxz * rxz) * (1.0 - ryz * ryz)).sqrt();
        let t =
            partial_cor_test(&X, &Y, &[&z], CorMethod::Pearson, &CorOptions::default()).unwrap();
        assert_close(t.estimate, want, 1e-12);
        assert_eq!(t.df, vec![6.0]);
        let tt = want * (6.0 / (1.0 - want * want)).sqrt();
        assert_close(t.statistic, tt, 1e-12);
        assert_close(t.p_value, 2.0 * student_t_sf(tt.abs(), 6.0), 1e-12);
        // No controls: Pearson's test.
        let t0 = partial_cor_test(&X, &Y, &[], CorMethod::Pearson, &CorOptions::default()).unwrap();
        assert_close(t0.estimate, rxy, 1e-12);
    }

    #[test]
    fn matrix_nan_handling() {
        let a = [1.0, 2.0, 3.0, 4.0, f64::NAN];
        let b = [2.0, 4.0, 5.0, 4.0, 5.0];
        let c = [1.0, f64::NAN, 2.0, 3.0, 4.0];
        let m = correlation_matrix(&[&a, &b, &c], CorMethod::Pearson, NanPolicy::Pairwise);
        assert_eq!(m.n[0][1], 4);
        assert_eq!(m.n[1][2], 4);
        assert_eq!(m.r[0][0], 1.0);
        // Pairwise rows: Sxy=7/2, Sxx=5, Syy=19/4. Allow 1e-10 relative error.
        let pairwise = 7.0 / 95.0_f64.sqrt();
        assert_close(m.r[0][1], pairwise, 1e-10 * pairwise);
        assert_eq!(m.r[0][1], m.r[1][0]);
        let m = correlation_matrix(&[&a, &b, &c], CorMethod::Pearson, NanPolicy::Complete);
        assert_eq!(m.n[0][1], 3);
        // Complete rows: Sxy=2, Sxx=14/3, Syy=2.
        let complete = (3.0_f64 / 7.0).sqrt();
        assert_close(m.r[1][2], complete, 1e-10 * complete);
        assert!(m.p_value[1][1].is_nan());
    }
}
