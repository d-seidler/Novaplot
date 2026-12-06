//! Maximum-likelihood distribution fits with goodness of fit (STA-02).
//!
//! [`fit_mle`] estimates the parameters like `scipy.stats.<dist>.fit(x, floc=0)` (closed
//! forms for Normal, Log-normal, Exponential, Uniform, Poisson and Binomial; Newton
//! iterations for Gamma, Weibull and Beta). [`fit_distribution`] adds the log-likelihood,
//! AIC, BIC and three goodness-of-fit tests: [`ks_test`], [`anderson_darling_test`] and
//! [`chi_square_gof`].
//!
//! # Conventions
//!
//! - Location is fixed at 0 (scipy `floc=0`); Beta also has scale 1 (`fscale=1`), so its
//!   data must lie strictly inside `(0, 1)`. Uniform takes `low = min`, `high = max` (scipy's
//!   `uniform.fit`). The Normal SD is the MLE with `n` in the denominator.
//! - `AIC = 2k − 2 ln L`, `BIC = k ln n − 2 ln L` with `k` the number of fitted parameters
//!   (the fixed `n` of a Binomial does not count).
//! - The KS and Anderson–Darling p-values assume fully specified parameters. With fitted
//!   parameters they are conservative (too large); use [`super::lilliefors`] or
//!   [`super::anderson_normal`] for a normality test.

use statrs::distribution::{ChiSquared, ContinuousCDF};
use statrs::function::gamma::digamma;

use super::frequency::{edges_sorted, histogram_with_edges};
use super::{
    BinRule, Distribution, HistogramOptions, NeumaierSum, StatsError, TestResult, central_moments,
    check_alpha, sorted_finite,
};

/// Which distribution [`fit_mle`] and [`fit_distribution`] fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistKind {
    /// [`Distribution::Normal`].
    Normal,
    /// [`Distribution::LogNormal`] (data > 0).
    LogNormal,
    /// [`Distribution::Exponential`] (data ≥ 0).
    Exponential,
    /// [`Distribution::Gamma`] (data > 0).
    Gamma,
    /// [`Distribution::Weibull`] (data > 0).
    Weibull,
    /// [`Distribution::Beta`] (data in `(0, 1)`).
    Beta,
    /// [`Distribution::Uniform`].
    Uniform,
    /// [`Distribution::Poisson`] (non-negative integers).
    Poisson,
    /// [`Distribution::Binomial`] with a known number of trials (integers `0..=n`).
    Binomial {
        /// Number of trials (not fitted).
        n: u64,
    },
}

impl DistKind {
    /// Number of fitted parameters.
    pub fn n_params(self) -> usize {
        match self {
            DistKind::Exponential | DistKind::Poisson | DistKind::Binomial { .. } => 1,
            _ => 2,
        }
    }
}

/// Options of [`fit_distribution`].
#[derive(Clone, Debug, PartialEq)]
pub struct DistFitOptions {
    /// Bins of the χ² test for continuous distributions (default Sturges). Discrete
    /// distributions use one bin per integer between the smallest and largest value.
    pub bins: BinRule,
    /// Significance level of the test decisions (default 0.05).
    pub alpha: f64,
}

impl Default for DistFitOptions {
    fn default() -> Self {
        Self {
            bins: BinRule::Sturges,
            alpha: 0.05,
        }
    }
}

/// χ² goodness-of-fit test on binned data, as returned by [`chi_square_gof`].
#[derive(Clone, Debug, PartialEq)]
pub struct ChiSquareGof {
    /// Edges of the bins after merging (the outer bins extend to the ends of the support
    /// for the expected counts).
    pub edges: Vec<f64>,
    /// Observed counts per bin.
    pub observed: Vec<f64>,
    /// Expected counts per bin, `n · P(bin)`.
    pub expected: Vec<f64>,
    /// Degrees of freedom `bins − 1 − fitted parameters`.
    pub df: f64,
    /// `Σ (O − E)² / E` with its χ² p-value (NaN if `df < 1`).
    pub test: TestResult,
}

/// A fitted distribution with likelihood and goodness of fit, from [`fit_distribution`].
#[derive(Clone, Debug, PartialEq)]
pub struct DistFit {
    /// The fitted distribution.
    pub distribution: Distribution,
    /// Number of values used.
    pub n: usize,
    /// Number of skipped values (NaN or ±∞).
    pub missing: usize,
    /// Number of fitted parameters `k`.
    pub n_params: usize,
    /// Log-likelihood `Σ ln f(xᵢ)`.
    pub log_likelihood: f64,
    /// Akaike information criterion `2k − 2 ln L`.
    pub aic: f64,
    /// Bayesian information criterion `k ln n − 2 ln L`.
    pub bic: f64,
    /// Kolmogorov–Smirnov test (continuous distributions only).
    pub ks: Option<TestResult>,
    /// Anderson–Darling test (continuous distributions only).
    pub anderson_darling: Option<TestResult>,
    /// χ² test on bins with expected count ≥ 5.
    pub chi_square: ChiSquareGof,
}

/// Maximum-likelihood estimate of `kind` for the finite values of `data`.
///
/// Fails with [`StatsError::TooFewValues`], [`StatsError::ConstantData`] (where the spread
/// is needed), [`StatsError::OutOfSupport`] for values the distribution cannot produce, or
/// [`StatsError::NoConvergence`].
pub fn fit_mle(data: &[f64], kind: DistKind) -> Result<Distribution, StatsError> {
    fit_sorted(&sorted_finite(data), kind)
}

fn mean_of(x: impl Iterator<Item = f64>, n: usize) -> f64 {
    let mut s = NeumaierSum::default();
    for v in x {
        s.add(v);
    }
    s.total() / n as f64
}

fn need(x: &[f64], n: usize) -> Result<(), StatsError> {
    if x.len() < n {
        Err(StatsError::TooFewValues {
            needed: n,
            got: x.len(),
        })
    } else {
        Ok(())
    }
}

fn not_constant(x: &[f64]) -> Result<(), StatsError> {
    if x[0] == x[x.len() - 1] {
        Err(StatsError::ConstantData)
    } else {
        Ok(())
    }
}

fn support(ok: bool, what: &str) -> Result<(), StatsError> {
    if ok {
        Ok(())
    } else {
        Err(StatsError::OutOfSupport(what.into()))
    }
}

/// [`fit_mle`] for ascending finite `x`.
fn fit_sorted(x: &[f64], kind: DistKind) -> Result<Distribution, StatsError> {
    let n = x.len();
    match kind {
        DistKind::Normal | DistKind::Uniform => {
            need(x, 2)?;
            not_constant(x)?;
            if kind == DistKind::Uniform {
                return Ok(Distribution::Uniform {
                    low: x[0],
                    high: x[n - 1],
                });
            }
            let mo = central_moments(x);
            Ok(Distribution::Normal {
                mean: mo.mean,
                sd: mo.sd_pop(),
            })
        }
        DistKind::LogNormal => {
            need(x, 2)?;
            support(x[0] > 0.0, "log-normal fit needs all values > 0")?;
            not_constant(x)?;
            let lx: Vec<f64> = x.iter().map(|v| v.ln()).collect();
            let mo = central_moments(&lx);
            Ok(Distribution::LogNormal {
                mu: mo.mean,
                sigma: mo.sd_pop(),
            })
        }
        DistKind::Exponential => {
            need(x, 1)?;
            support(x[0] >= 0.0, "exponential fit needs all values ≥ 0")?;
            let scale = mean_of(x.iter().copied(), n);
            support(scale > 0.0, "exponential fit needs a value > 0")?;
            Ok(Distribution::Exponential { scale })
        }
        DistKind::Gamma => {
            need(x, 2)?;
            support(x[0] > 0.0, "gamma fit needs all values > 0")?;
            not_constant(x)?;
            let mean = mean_of(x.iter().copied(), n);
            // s = ln x̄ − mean(ln x) > 0; solve ln k − ψ(k) = s (Choi & Wette 1969 start).
            let s = (mean.ln() - mean_of(x.iter().map(|v| v.ln()), n)).max(f64::MIN_POSITIVE);
            let k0 = (3.0 - s + ((s - 3.0) * (s - 3.0) + 24.0 * s).sqrt()) / (12.0 * s);
            let shape = solve_increasing(
                |k| (s - k.ln() + digamma(k), trigamma(k) - 1.0 / k),
                k0,
                "gamma shape",
            )?;
            Ok(Distribution::Gamma {
                shape,
                scale: mean / shape,
            })
        }
        DistKind::Weibull => {
            need(x, 2)?;
            support(x[0] > 0.0, "Weibull fit needs all values > 0")?;
            not_constant(x)?;
            // Scaling by the maximum keeps y^c in range; the shape equation is invariant.
            let top = x[n - 1];
            let ly: Vec<f64> = x.iter().map(|v| (v / top).ln()).collect();
            let mean_ly = mean_of(ly.iter().copied(), n);
            let sd_ly = central_moments(&ly).sd_pop();
            let c0 = std::f64::consts::PI / (sd_ly * 6f64.sqrt());
            let shape = solve_increasing(
                |c| {
                    let (mut b, mut a, mut cc) = (0.0, 0.0, 0.0);
                    for &l in &ly {
                        let yc = (c * l).exp();
                        b += yc;
                        a += yc * l;
                        cc += yc * l * l;
                    }
                    (
                        a / b - 1.0 / c - mean_ly,
                        (cc * b - a * a) / (b * b) + 1.0 / (c * c),
                    )
                },
                c0,
                "Weibull shape",
            )?;
            let mean_yc = mean_of(ly.iter().map(|l| (shape * l).exp()), n);
            Ok(Distribution::Weibull {
                shape,
                scale: top * mean_yc.powf(1.0 / shape),
            })
        }
        DistKind::Beta => {
            need(x, 2)?;
            support(
                x[0] > 0.0 && x[n - 1] < 1.0,
                "beta fit needs all values strictly between 0 and 1",
            )?;
            not_constant(x)?;
            fit_beta(x)
        }
        DistKind::Poisson => {
            need(x, 1)?;
            support(
                x.iter().all(|v| *v >= 0.0 && v.fract() == 0.0),
                "Poisson fit needs non-negative integers",
            )?;
            let lambda = mean_of(x.iter().copied(), n);
            support(lambda > 0.0, "Poisson fit needs a value > 0")?;
            Ok(Distribution::Poisson { lambda })
        }
        DistKind::Binomial { n: trials } => {
            need(x, 1)?;
            if trials == 0 {
                return Err(StatsError::InvalidParameter(
                    "binomial number of trials must be at least 1".into(),
                ));
            }
            support(
                x.iter()
                    .all(|v| *v >= 0.0 && *v <= trials as f64 && v.fract() == 0.0),
                "binomial fit needs integers between 0 and n",
            )?;
            Ok(Distribution::Binomial {
                n: trials,
                p: mean_of(x.iter().copied(), n) / trials as f64,
            })
        }
    }
}

/// Beta MLE: Newton on `ψ(a) − ψ(a+b) = mean ln x`, `ψ(b) − ψ(a+b) = mean ln(1−x)`,
/// started from the method of moments.
fn fit_beta(x: &[f64]) -> Result<Distribution, StatsError> {
    let n = x.len();
    let g1 = mean_of(x.iter().map(|v| v.ln()), n);
    let g2 = mean_of(x.iter().map(|v| (-v).ln_1p()), n);
    let mo = central_moments(x);
    let (m, v) = (mo.mean, mo.m2 * mo.scale * mo.scale);
    let common = m * (1.0 - m) / v - 1.0;
    let (mut a, mut b) = if common > 0.0 {
        (m * common, (1.0 - m) * common)
    } else {
        (1.0, 1.0)
    };
    for _ in 0..200 {
        let ab = digamma(a + b);
        let f1 = digamma(a) - ab - g1;
        let f2 = digamma(b) - ab - g2;
        let tab = trigamma(a + b);
        let (j11, j12, j22) = (trigamma(a) - tab, -tab, trigamma(b) - tab);
        let det = j11 * j22 - j12 * j12;
        let mut da = (j22 * f1 - j12 * f2) / det;
        let mut db = (j11 * f2 - j12 * f1) / det;
        if !(da.is_finite() && db.is_finite()) {
            break;
        }
        while a - da <= 0.0 || b - db <= 0.0 {
            da *= 0.5;
            db *= 0.5;
        }
        a -= da;
        b -= db;
        if da.abs() <= 1e-13 * a && db.abs() <= 1e-13 * b {
            return Ok(Distribution::Beta { a, b });
        }
    }
    Err(StatsError::NoConvergence("beta shape parameters".into()))
}

/// Root of a function that increases on `(0, ∞)`, by Newton steps kept inside a bracket.
/// `f` returns the value and the derivative.
fn solve_increasing(f: impl Fn(f64) -> (f64, f64), x0: f64, what: &str) -> Result<f64, StatsError> {
    let (mut lo, mut hi) = (0.0, f64::INFINITY);
    let mut x = if x0 > 0.0 && x0.is_finite() { x0 } else { 1.0 };
    for _ in 0..500 {
        let (v, dv) = f(x);
        if v.is_nan() {
            break;
        }
        if v == 0.0 {
            return Ok(x);
        }
        if v < 0.0 {
            lo = x;
        } else {
            hi = x;
        }
        let mut next = x - v / dv;
        if !(next > lo && next < hi) {
            next = if hi.is_finite() {
                0.5 * (lo + hi)
            } else {
                2.0 * x
            };
        }
        if (next - x).abs() <= 1e-14 * x {
            return Ok(next);
        }
        x = next;
    }
    Err(StatsError::NoConvergence(format!(
        "{what} did not converge"
    )))
}

/// Trigamma function `ψ'(x)` for `x > 0` (recurrence up to 10, then the asymptotic series).
pub(crate) fn trigamma(mut x: f64) -> f64 {
    let mut acc = 0.0;
    while x < 10.0 {
        acc += 1.0 / (x * x);
        x += 1.0;
    }
    let z = 1.0 / (x * x);
    acc + 1.0 / x
        + z / 2.0
        + z / x
            * (1.0 / 6.0
                + z * (-1.0 / 30.0 + z * (1.0 / 42.0 + z * (-1.0 / 30.0 + z * 5.0 / 66.0))))
}

/// Fails unless `dist` is a valid continuous distribution.
fn continuous(dist: &Distribution) -> Result<(), StatsError> {
    dist.validate()?;
    if dist.is_discrete() {
        return Err(StatsError::InvalidParameter(
            "this test needs a continuous distribution".into(),
        ));
    }
    Ok(())
}

/// One-sample two-sided Kolmogorov–Smirnov test of `data` against `dist`, like
/// `scipy.stats.kstest(x, cdf)`.
///
/// The statistic is `D = sup |Fₙ(x) − F(x)|`. The p-value uses the exact distribution of
/// `D` (Marsaglia, Tsang & Wang 2003) for n ≤ 2000 and the Kolmogorov limit with
/// Stephens' correction `(√n + 0.12 + 0.11/√n) D` beyond.
pub fn ks_test(data: &[f64], dist: &Distribution, alpha: f64) -> Result<TestResult, StatsError> {
    check_alpha(alpha)?;
    continuous(dist)?;
    let x = sorted_finite(data);
    need(&x, 1)?;
    let d = ks_statistic(&x, |v| dist.cdf(v));
    Ok(TestResult::new(d, kolmogorov_sf(x.len(), d), alpha))
}

/// `sup |Fₙ − F|` for ascending `x`.
pub(crate) fn ks_statistic(x: &[f64], cdf: impl Fn(f64) -> f64) -> f64 {
    let nf = x.len() as f64;
    x.iter().enumerate().fold(0.0f64, |d, (i, &v)| {
        let f = cdf(v);
        d.max((i + 1) as f64 / nf - f).max(f - i as f64 / nf)
    })
}

/// `P(Dₙ ≥ d)` for the two-sided one-sample KS statistic.
pub(crate) fn kolmogorov_sf(n: usize, d: f64) -> f64 {
    if d.is_nan() {
        return f64::NAN;
    }
    if d >= 1.0 {
        return 0.0;
    }
    let nf = n as f64;
    if d <= 0.5 / nf {
        return 1.0;
    }
    if n <= 2000 {
        return (1.0 - kolmogorov_cdf_mtw(n, d)).clamp(0.0, 1.0);
    }
    let sn = nf.sqrt();
    kolmogorov_limit_sf((sn + 0.12 + 0.11 / sn) * d)
}

/// Survival function of the Kolmogorov distribution, `P(K > λ)`.
pub(crate) fn kolmogorov_limit_sf(lambda: f64) -> f64 {
    if lambda <= 0.0 {
        return 1.0;
    }
    if lambda < 1.0 {
        // P(K ≤ λ) = √(2π)/λ Σ exp(−(2j−1)² π² / (8λ²)), fast for small λ.
        let c = -std::f64::consts::PI.powi(2) / (8.0 * lambda * lambda);
        let s: f64 = (1..=6)
            .map(|j| {
                let k = (2 * j - 1) as f64;
                (c * k * k).exp()
            })
            .sum();
        return 1.0 - (2.0 * std::f64::consts::PI).sqrt() / lambda * s;
    }
    let s: f64 = (1..=100)
        .map(|j| {
            let j = j as f64;
            let t = (-2.0 * j * j * lambda * lambda).exp();
            if (j as u64).is_multiple_of(2) { -t } else { t }
        })
        .sum();
    (2.0 * s).clamp(0.0, 1.0)
}

/// `P(Dₙ < d)`, Marsaglia, Tsang & Wang (2003), "Evaluating Kolmogorov's distribution",
/// J. Stat. Softw. 8(18), including their quick right-tail approximation.
fn kolmogorov_cdf_mtw(n: usize, d: f64) -> f64 {
    let nf = n as f64;
    let s = d * d * nf;
    if s > 7.24 || (s > 3.76 && n > 99) {
        return 1.0 - 2.0 * (-(2.000071 + 0.331 / nf.sqrt() + 1.409 / nf) * s).exp();
    }
    let k = (nf * d) as usize + 1;
    let m = 2 * k - 1;
    let h = k as f64 - nf * d;
    let mut hm = vec![0.0; m * m];
    for i in 0..m {
        for j in 0..m {
            if i + 1 >= j {
                hm[i * m + j] = 1.0;
            }
        }
    }
    for i in 0..m {
        hm[i * m] -= h.powi(i as i32 + 1);
        hm[(m - 1) * m + i] -= h.powi((m - i) as i32);
    }
    if 2.0 * h - 1.0 > 0.0 {
        hm[(m - 1) * m] += (2.0 * h - 1.0).powi(m as i32);
    }
    for i in 0..m {
        for j in 0..m {
            if i + 1 > j {
                for g in 1..=(i + 1 - j) {
                    hm[i * m + j] /= g as f64;
                }
            }
        }
    }
    let (q, mut eq) = mat_power(&hm, m, n);
    let mut s = q[(k - 1) * m + k - 1];
    for i in 1..=n {
        s = s * i as f64 / nf;
        if s < 1e-140 {
            s *= 1e140;
            eq -= 140;
        }
    }
    s * 10f64.powi(eq)
}

fn mat_mul(a: &[f64], b: &[f64], m: usize) -> Vec<f64> {
    let mut c = vec![0.0; m * m];
    for i in 0..m {
        for k in 0..m {
            let aik = a[i * m + k];
            if aik != 0.0 {
                for j in 0..m {
                    c[i * m + j] += aik * b[k * m + j];
                }
            }
        }
    }
    c
}

/// `A^n` as `(V, e)` with `A^n = V · 10^e`.
fn mat_power(a: &[f64], m: usize, n: usize) -> (Vec<f64>, i32) {
    if n == 1 {
        return (a.to_vec(), 0);
    }
    let (v, ev) = mat_power(a, m, n / 2);
    let b = mat_mul(&v, &v, m);
    // `a` itself is never rescaled, so the exponent is 2·ev either way.
    let mut v = if n.is_multiple_of(2) {
        b
    } else {
        mat_mul(a, &b, m)
    };
    let mut e = 2 * ev;
    if v[(m / 2) * m + m / 2] > 1e140 {
        for t in &mut v {
            *t *= 1e-140;
        }
        e += 140;
    }
    (v, e)
}

/// Anderson–Darling test of `data` against the fully specified `dist`.
///
/// `A² = −n − Σ (2i−1)/n [ln F(xᵢ) + ln(1 − F(x₍ₙ₊₁₋ᵢ₎))]`; the p-value is from the
/// finite-n distribution of Marsaglia & Marsaglia (2004), "Evaluating the Anderson–Darling
/// distribution", J. Stat. Softw. 9(2) (R `ADGofTest::ad.test`, `goftest::ad.test`).
pub fn anderson_darling_test(
    data: &[f64],
    dist: &Distribution,
    alpha: f64,
) -> Result<TestResult, StatsError> {
    check_alpha(alpha)?;
    continuous(dist)?;
    let x = sorted_finite(data);
    need(&x, 1)?;
    let a2 = ad_statistic(&x, |v| dist.cdf(v).ln(), |v| dist.sf(v).ln());
    Ok(TestResult::new(a2, 1.0 - ad_cdf(x.len(), a2), alpha))
}

/// A² for ascending `x` given `ln F` and `ln(1 − F)`.
pub(crate) fn ad_statistic(
    x: &[f64],
    ln_cdf: impl Fn(f64) -> f64,
    ln_sf: impl Fn(f64) -> f64,
) -> f64 {
    let n = x.len();
    let nf = n as f64;
    let mut s = NeumaierSum::default();
    for i in 0..n {
        s.add((2 * i + 1) as f64 * (ln_cdf(x[i]) + ln_sf(x[n - 1 - i])));
    }
    -nf - s.total() / nf
}

/// `P(A² < z)` for sample size `n` (Marsaglia & Marsaglia 2004, |error| < 2·10⁻⁶).
pub(crate) fn ad_cdf(n: usize, z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    if z <= 0.0 {
        return 0.0;
    }
    if z.is_infinite() {
        return 1.0;
    }
    let x = ad_inf(z);
    (x + ad_errfix(n as f64, x)).clamp(0.0, 1.0)
}

/// Limiting distribution `P(A² < z)` as n → ∞.
fn ad_inf(z: f64) -> f64 {
    if z < 2.0 {
        (-1.2337141 / z).exp() / z.sqrt()
            * (2.00012
                + (0.247105 - (0.0649821 - (0.0347962 - (0.011672 - 0.00168691 * z) * z) * z) * z)
                    * z)
    } else {
        (-(1.0776
            - (2.30695 - (0.43424 - (0.082433 - (0.008056 - 0.0003146 * z) * z) * z) * z) * z)
            .exp())
        .exp()
    }
}

/// Finite-n correction to [`ad_inf`] at `x = ad_inf(z)`.
fn ad_errfix(n: f64, x: f64) -> f64 {
    if x > 0.8 {
        return (-130.2137
            + (745.2337 - (1705.091 - (1950.646 - (1116.360 - 255.7844 * x) * x) * x) * x) * x)
            / n;
    }
    let c = 0.01265 + 0.1757 / n;
    if x < c {
        let t = x / c;
        let t = t.sqrt() * (1.0 - t) * (49.0 * t - 102.0);
        return t * (0.0037 / (n * n) + 0.00078 / n + 0.00006) / n;
    }
    let t = (x - c) / (0.8 - c);
    let t = -0.00022633 + (6.54034 - (14.6538 - (14.458 - (8.259 - 1.91864 * t) * t) * t) * t) * t;
    t * (0.04213 + 0.01365 / n) / n
}

/// χ² goodness-of-fit test of `data` against `dist` with `fitted_params` estimated
/// parameters, on the bins of `bins` (discrete distributions: one bin per integer).
///
/// Neighbouring bins are merged from the left until every expected count is at least 5
/// (a common rule of thumb); the outer bins extend to the ends of the support. Like
/// `scipy.stats.chisquare(observed, expected, ddof=fitted_params)`.
pub fn chi_square_gof(
    data: &[f64],
    dist: &Distribution,
    fitted_params: usize,
    bins: &BinRule,
    alpha: f64,
) -> Result<ChiSquareGof, StatsError> {
    check_alpha(alpha)?;
    dist.validate()?;
    let x = sorted_finite(data);
    need(&x, 1)?;
    let nf = x.len() as f64;
    let (lo, hi) = (x[0], x[x.len() - 1]);
    let edges = if dist.is_discrete() && hi - lo <= 1000.0 {
        let (a, b) = (lo.floor(), hi.floor());
        (0..=((b - a) as usize + 1))
            .map(|i| a - 0.5 + i as f64)
            .collect()
    } else {
        edges_sorted(
            &x,
            &HistogramOptions {
                bins: bins.clone(),
                range: None,
            },
        )?
    };
    let h = histogram_with_edges(&x, edges);
    let k = h.counts.len();
    // Bin probabilities with the outer bins open to the ends of the support.
    let prob: Vec<f64> = (0..k)
        .map(|i| {
            let below = if i == 0 { 0.0 } else { dist.cdf(h.edges[i]) };
            let upper = if i == k - 1 {
                1.0
            } else {
                dist.cdf(h.edges[i + 1])
            };
            upper - below
        })
        .collect();
    let mut edges = vec![h.edges[0]];
    let (mut observed, mut expected) = (Vec::new(), Vec::new());
    let (mut o, mut e) = (0.0, 0.0);
    for (i, (&count, &p)) in h.counts.iter().zip(&prob).enumerate() {
        o += count as f64;
        e += nf * p;
        if e >= 5.0 || i == k - 1 {
            if e < 5.0 && !expected.is_empty() {
                // Too little left over: merge into the previous bin.
                *observed.last_mut().unwrap() += o;
                *expected.last_mut().unwrap() += e;
                *edges.last_mut().unwrap() = h.edges[i + 1];
            } else {
                observed.push(o);
                expected.push(e);
                edges.push(h.edges[i + 1]);
            }
            (o, e) = (0.0, 0.0);
        }
    }
    let stat: f64 = observed
        .iter()
        .zip(&expected)
        .map(|(o, e)| (o - e) * (o - e) / e)
        .sum();
    let df = observed.len() as f64 - 1.0 - fitted_params as f64;
    let p = if df >= 1.0 {
        ChiSquared::new(df).map_or(f64::NAN, |c| c.sf(stat))
    } else {
        f64::NAN
    };
    Ok(ChiSquareGof {
        edges,
        observed,
        expected,
        df,
        test: TestResult::new(stat, p, alpha),
    })
}

/// Fits `kind` to the finite values of `data` by maximum likelihood and reports the
/// log-likelihood, AIC, BIC and goodness of fit.
pub fn fit_distribution(
    data: &[f64],
    kind: DistKind,
    opts: &DistFitOptions,
) -> Result<DistFit, StatsError> {
    check_alpha(opts.alpha)?;
    let x = sorted_finite(data);
    let dist = fit_sorted(&x, kind)?;
    let n = x.len();
    let k = kind.n_params();
    let mut ll = NeumaierSum::default();
    for &v in &x {
        ll.add(dist.ln_pdf(v));
    }
    let ll = ll.total();
    let (ks, ad) = if dist.is_discrete() {
        (None, None)
    } else {
        (
            Some(ks_test(&x, &dist, opts.alpha)?),
            Some(anderson_darling_test(&x, &dist, opts.alpha)?),
        )
    };
    Ok(DistFit {
        distribution: dist,
        n,
        missing: data.len() - n,
        n_params: k,
        log_likelihood: ll,
        aic: 2.0 * k as f64 - 2.0 * ll,
        bic: k as f64 * (n as f64).ln() - 2.0 * ll,
        ks,
        anderson_darling: ad,
        chi_square: chi_square_gof(&x, &dist, k, &opts.bins, opts.alpha)?,
    })
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    /// The `(i − 0.5)/n` quantiles of `d`: a sample whose MLE is close to `d`.
    fn quantile_sample(d: &Distribution, n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| d.quantile((i as f64 + 0.5) / n as f64))
            .collect()
    }

    #[test]
    fn trigamma_values() {
        // ψ'(1) = π²/6, ψ'(1/2) = π²/2, ψ'(10) = 0.10516633568168575 (scipy.special.polygamma)
        let pi2 = std::f64::consts::PI.powi(2);
        assert_close(trigamma(1.0), pi2 / 6.0, 1e-13);
        assert_close(trigamma(0.5), pi2 / 2.0, 1e-13);
        assert_close(trigamma(10.0), 0.10516633568168575, 1e-13);
    }

    #[test]
    fn closed_form_fits() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        // scipy.stats.norm.fit([1, 2, 3, 4, 5]) = (3.0, 1.4142135623730951)
        let f = fit_distribution(&x, DistKind::Normal, &DistFitOptions::default()).unwrap();
        assert_eq!(f.distribution.params()[0].1, 3.0);
        assert_close(f.distribution.params()[1].1, 2f64.sqrt(), 1e-15);
        // ln L = −n/2 ln(2πσ²) − n/2 with σ² = 2
        let ll = -2.5 * (4.0 * std::f64::consts::PI).ln() - 2.5;
        assert_close(f.log_likelihood, ll, 1e-13);
        assert_close(f.aic, 4.0 - 2.0 * ll, 1e-13);
        assert_close(f.bic, 2.0 * 5f64.ln() - 2.0 * ll, 1e-13);
        assert!(f.ks.is_some() && f.anderson_darling.is_some());

        assert_eq!(
            fit_mle(&x, DistKind::Exponential).unwrap(),
            Distribution::Exponential { scale: 3.0 }
        );
        assert_eq!(
            fit_mle(&x, DistKind::Uniform).unwrap(),
            Distribution::Uniform {
                low: 1.0,
                high: 5.0
            }
        );
        let e = std::f64::consts::E;
        let Distribution::LogNormal { mu, sigma } =
            fit_mle(&[1.0, e, e * e], DistKind::LogNormal).unwrap()
        else {
            panic!()
        };
        assert_close(mu, 1.0, 1e-15);
        assert_close(sigma, (2.0f64 / 3.0).sqrt(), 1e-14);
        assert_eq!(
            fit_mle(&[0.0, 1.0, 2.0, 5.0], DistKind::Poisson).unwrap(),
            Distribution::Poisson { lambda: 2.0 }
        );
        assert_eq!(
            fit_mle(&[0.0, 1.0, 2.0, 5.0], DistKind::Binomial { n: 10 }).unwrap(),
            Distribution::Binomial { n: 10, p: 0.2 }
        );
    }

    #[test]
    fn iterative_fits_recover_parameters() {
        // Not cross-checked against scipy: the fits are checked through their likelihood
        // equations and by recovering the parameters of a quantile sample.
        let cases = [
            (
                Distribution::Gamma {
                    shape: 2.5,
                    scale: 1.3,
                },
                DistKind::Gamma,
            ),
            (
                Distribution::Weibull {
                    shape: 1.7,
                    scale: 40.0,
                },
                DistKind::Weibull,
            ),
            (Distribution::Beta { a: 2.0, b: 5.0 }, DistKind::Beta),
            (
                Distribution::Gamma {
                    shape: 0.4,
                    scale: 10.0,
                },
                DistKind::Gamma,
            ),
        ];
        for (truth, kind) in cases {
            let x = quantile_sample(&truth, 400);
            let fit = fit_mle(&x, kind).unwrap();
            for ((_, want), (_, got)) in truth.params().iter().zip(fit.params()) {
                assert!(
                    (got - want).abs() < 0.03 * want,
                    "{kind:?}: {got} vs {want}"
                );
            }
            // The MLE is a maximum: moving any parameter lowers the likelihood.
            let ll = |d: &Distribution| x.iter().map(|&v| d.ln_pdf(v)).sum::<f64>();
            let best = ll(&fit);
            let p = fit.params();
            for i in 0..2 {
                for f in [0.999, 1.001] {
                    let (mut a, mut b) = (p[0].1, p[1].1);
                    if i == 0 {
                        a *= f
                    } else {
                        b *= f
                    }
                    let moved = match fit {
                        Distribution::Gamma { .. } => Distribution::Gamma { shape: a, scale: b },
                        Distribution::Weibull { .. } => {
                            Distribution::Weibull { shape: a, scale: b }
                        }
                        _ => Distribution::Beta { a, b },
                    };
                    assert!(ll(&moved) < best, "{kind:?} not at maximum");
                }
            }
        }
        // Gamma likelihood equation: ln k − ψ(k) = ln x̄ − mean ln x.
        let x = [0.5, 1.2, 2.0, 2.2, 3.9, 7.5];
        let Distribution::Gamma { shape, scale } = fit_mle(&x, DistKind::Gamma).unwrap() else {
            panic!()
        };
        let mean = x.iter().sum::<f64>() / 6.0;
        let mlog = x.iter().map(|v: &f64| v.ln()).sum::<f64>() / 6.0;
        assert_close(shape.ln() - digamma(shape), mean.ln() - mlog, 1e-12);
        assert_close(shape * scale, mean, 1e-12);
    }

    #[test]
    fn fit_errors() {
        assert_eq!(
            fit_mle(&[1.0], DistKind::Normal),
            Err(StatsError::TooFewValues { needed: 2, got: 1 })
        );
        assert_eq!(
            fit_mle(&[2.0, 2.0, 2.0], DistKind::Gamma),
            Err(StatsError::ConstantData)
        );
        assert!(matches!(
            fit_mle(&[-1.0, 2.0], DistKind::Weibull),
            Err(StatsError::OutOfSupport(_))
        ));
        assert!(matches!(
            fit_mle(&[0.5, 1.0], DistKind::Beta),
            Err(StatsError::OutOfSupport(_))
        ));
        assert!(matches!(
            fit_mle(&[0.5, 1.0], DistKind::Poisson),
            Err(StatsError::OutOfSupport(_))
        ));
        assert!(fit_mle(&[0.0, 0.0], DistKind::Exponential).is_err());
        assert!(fit_mle(&[f64::NAN, 1.0], DistKind::Uniform).is_err());
    }

    #[test]
    fn kolmogorov_distribution() {
        // n = 1: P(D ≤ d) = 2d − 1 on [1/2, 1].
        assert_close(kolmogorov_sf(1, 0.75), 0.5, 1e-12);
        // 1/(2n) ≤ d ≤ 1/n: P(D ≤ d) = n! (2d − 1/n)^n (Durbin 1973).
        let d: f64 = 0.3;
        assert_close(
            kolmogorov_sf(3, d),
            1.0 - 6.0 * (2.0 * d - 1.0 / 3.0).powi(3),
            1e-12,
        );
        // Massey (1951) table critical values (3 digits): n = 10: D₀.₀₅ = 0.409,
        // D₀.₀₁ = 0.490; n = 20: D₀.₀₅ = 0.294.
        assert!((kolmogorov_sf(10, 0.409) - 0.05).abs() < 0.002);
        assert!((kolmogorov_sf(10, 0.490) - 0.01).abs() < 0.001);
        assert!((kolmogorov_sf(20, 0.294) - 0.05).abs() < 0.002);
        // Kolmogorov limit: P(K > 1.3581) = 0.05, P(K > 1.6276) = 0.01.
        assert_close(kolmogorov_limit_sf(1.3581), 0.05, 1e-3);
        assert_close(kolmogorov_limit_sf(1.6276), 0.01, 1e-3);
        // Both series agree at the switch.
        let a = kolmogorov_limit_sf(1.0 - 1e-12);
        let b = kolmogorov_limit_sf(1.0);
        assert_close(a, b, 1e-10);
        // Large n uses the limit; small d gives p = 1.
        assert!((kolmogorov_sf(5000, 1.3581 / 5000f64.sqrt()) - 0.05).abs() < 0.002);
        assert_eq!(kolmogorov_sf(10, 0.01), 1.0);
        assert_eq!(kolmogorov_sf(10, 1.0), 0.0);
    }

    #[test]
    fn ks_against_uniform() {
        // D = 0.2333… for [0.1, 0.5, 0.9] vs U(0, 1); p = 1 − 3! (2D − 1/3)³.
        let u = Distribution::Uniform {
            low: 0.0,
            high: 1.0,
        };
        let r = ks_test(&[0.9, 0.1, 0.5], &u, 0.05).unwrap();
        assert_close(r.statistic, 0.7 / 3.0, 1e-14);
        assert_close(
            r.p_value,
            1.0 - 6.0 * (1.4f64 / 3.0 - 1.0 / 3.0).powi(3),
            1e-12,
        );
        assert!(!r.reject);
        assert!(ks_test(&[1.0], &Distribution::Poisson { lambda: 1.0 }, 0.05).is_err());
        assert!(ks_test(&[], &u, 0.05).is_err());
        assert!(ks_test(&[0.5], &u, 1.5).is_err());
    }

    #[test]
    fn anderson_darling_distribution() {
        // Asymptotic case-0 critical values (Anderson & Darling 1954; Stephens 1974):
        // 1.933 (10 %), 2.492 (5 %), 3.857 (1 %).
        assert!((ad_inf(1.933) - 0.90).abs() < 1e-3);
        assert!((ad_inf(2.492) - 0.95).abs() < 1e-3);
        assert!((ad_inf(3.857) - 0.99).abs() < 1e-3);
        // The finite-n correction is small and vanishes for large n.
        assert!((ad_cdf(10, 2.492) - 0.95).abs() < 2e-3);
        assert!((ad_cdf(100_000, 2.492) - ad_inf(2.492)).abs() < 1e-5);
        // A² of a single point at the median: −1 − (ln ½ + ln ½) = 2 ln 2 − 1.
        let n01 = Distribution::Normal { mean: 0.0, sd: 1.0 };
        let r = anderson_darling_test(&[0.0], &n01, 0.05).unwrap();
        assert_close(r.statistic, 2.0 * 2f64.ln() - 1.0, 1e-14);
        // Far-off data is rejected.
        let r = anderson_darling_test(&[5.0, 6.0, 7.0, 8.0, 9.0], &n01, 0.05).unwrap();
        assert!(r.reject && r.p_value < 1e-3);
    }

    #[test]
    fn chi_square_bins() {
        // Exactly expected counts give χ² = 0: the four quarters of U(0, 4) with 10 each.
        let x: Vec<f64> = (0..40).map(|i| (i as f64 + 0.5) / 10.0).collect();
        let u = Distribution::Uniform {
            low: 0.0,
            high: 4.0,
        };
        let g = chi_square_gof(
            &x,
            &u,
            0,
            &BinRule::Edges(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            0.05,
        )
        .unwrap();
        assert_eq!(g.observed, vec![10.0; 4]);
        assert_close(g.test.statistic, 0.0, 1e-12);
        assert_eq!(g.df, 3.0);
        assert_close(g.test.p_value, 1.0, 1e-12);
        // Merging: 2 bins of expected 2.5 merge into one; df < 1 gives no p-value.
        let g = chi_square_gof(&x[..5], &u, 0, &BinRule::Count(2), 0.05).unwrap();
        assert_eq!(g.observed.len(), 1);
        assert!(g.test.p_value.is_nan());
        // Discrete: one bin per integer, tails open; χ² by hand for Poisson(1).
        let data = [
            0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 3.0, 0.0, 1.0, 0.0, 1.0, 0.0,
        ];
        let p1 = Distribution::Poisson { lambda: 1.0 };
        let g = chi_square_gof(&data, &p1, 1, &BinRule::Auto, 0.05).unwrap();
        let total: f64 = g.expected.iter().sum();
        assert_close(total, 15.0, 1e-12);
        assert!(g.expected.iter().all(|&e| e >= 5.0));
    }

    #[test]
    fn discrete_fit_report() {
        let data = [0.0, 1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 4.0, 6.0];
        let f = fit_distribution(&data, DistKind::Poisson, &DistFitOptions::default()).unwrap();
        assert_eq!(f.distribution, Distribution::Poisson { lambda: 2.4 });
        assert!(f.ks.is_none() && f.anderson_darling.is_none());
        // Product of the ten Poisson masses: exp(-24) · 2.4^24 / ∏ k!.
        // The non-unit factorials are three 2!, two 3!, one 4! and one 6!.
        let ll = -24.0 + 24.0 * 2.4_f64.ln() - (8.0_f64 * 36.0 * 24.0 * 720.0).ln();
        assert_close(f.log_likelihood, ll, 1e-10);
        assert_eq!(f.n_params, 1);
    }
}
