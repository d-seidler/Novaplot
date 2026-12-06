//! Descriptive statistics on columns, rows and groups (STA-01).
//!
//! [`describe`] summarises one sample ([`Describe`]). [`describe_rows`] summarises each row
//! across several columns, and [`describe_groups`] summarises each group of a grouping column.
//!
//! # Conventions
//!
//! - **Missing values:** NaN and ±∞ are skipped and counted in [`Describe::missing`].
//! - **Undefined statistics are NaN** (e.g. the SD of one value, the skewness of two). The
//!   geometric and harmonic means are `None` unless all values are positive.
//! - **SD and variance** are the sample forms with `n − 1` in the denominator.
//! - **Skewness and kurtosis** are the sample-adjusted estimators `G₁` and `G₂` (Joanes &
//!   Gill 1998; R `e1071::skewness/kurtosis(type = 2)`, Excel `SKEW`/`KURT`, SAS and SPSS):
//!   with `mₖ = Σ(xᵢ − x̄)ᵏ / n`, `g₁ = m₃ / m₂^{3/2}`, `g₂ = m₄ / m₂² − 3`,
//!   `G₁ = g₁ √(n(n − 1)) / (n − 2)` (needs n ≥ 3) and
//!   `G₂ = ((n + 1) g₂ + 6)(n − 1) / ((n − 2)(n − 3))` (excess kurtosis, needs n ≥ 4).
//! - **Quantiles** (median, quartiles, percentiles) use [`DescribeOptions::quantile`],
//!   default R type 7; see [`QuantileType`] for which type other programs use.
//!
//! # Numerics
//!
//! The mean is a compensated (Neumaier) sum divided by `n`; the central moments are
//! compensated sums of deviations from that mean, and the variance uses the corrected
//! two-pass formula `(Σd² − (Σd)²/n) / (n − 1)`. Offsets like `10⁹ + small noise` therefore
//! lose no digits. Quantiles sort a copy of the finite values (`O(n log n)`).
//!
//! # Further modules
//!
//! - Frequency counts and histogram binning (STA-02): [`histogram`], [`count_values`],
//!   [`count_categories`].
//! - Probability distributions (STA-02): [`Distribution`].
//! - Maximum-likelihood distribution fits with goodness of fit (STA-02): [`fit_distribution`].
//! - Normality tests (STA-06): [`shapiro_wilk`], [`lilliefors`], [`anderson_normal`],
//!   [`dagostino_pearson`], [`jarque_bera`].
//! - Outlier tests (STA-10): [`grubbs`], [`dixon_q`], [`tukey_fences`],
//!   [`modified_z_score`], [`generalized_esd`].
//! - Cross tabulation and contingency tests (STA-10): [`crosstab`], [`chi2_contingency`],
//!   [`fisher_exact`], [`cramers_v`].
//! - Parametric hypothesis tests (STA-03): t-, z-, variance, proportion and Poisson tests
//!   ([`t_test_two`], [`var_test`], [`binom_test`], …) returning a [`HypothesisTest`].
//! - ANOVA and post-hoc tests (STA-04, STA-11): [`anova_one_way`], [`anova_welch`],
//!   [`anova_factorial`] (Type I/II/III), [`anova_repeated`], [`post_hoc`]; the studentized
//!   range distribution [`ptukey`], [`qtukey`].
//! - Nonparametric tests (STA-05): [`wilcoxon_signed_rank`], [`mann_whitney`],
//!   [`sign_test`], [`kruskal_wallis`] with [`dunn_test`], [`friedman`], [`ks_test_two`],
//!   [`median_test`]; p-value adjustment [`p_adjust`].
//! - Correlation (STA-07): [`cor_test`] (Pearson, Spearman, Kendall),
//!   [`partial_cor_test`], [`correlation_matrix`].
//! - ROC curves (WP-702): [`roc`] (AUC with DeLong SE, Youden threshold),
//!   [`roc_test_delong`].
//! - Survival analysis (WP-702): [`kaplan_meier`], [`kaplan_meier_groups`],
//!   [`log_rank_test`] (log-rank, Peto–Peto, Gehan–Wilcoxon).
//! - Statistical process control (STA-14): module [`spc`] with control-chart constants,
//!   X̄–R, X̄–S, I-MR, p, np, c and u charts, run rules and capability indices.
//! - Time series: module [`timeseries`] with ACF/PACF, portmanteau tests, ARIMA,
//!   exponential smoothing, decomposition (classical, STL) and unit-root tests.
//!
//! The tests return a [`TestResult`] (statistic, p-value and the decision at a level α) and
//! fail with a [`StatsError`] on input they cannot handle (too few values, constant data, …).

mod anova;
mod correlation;
mod crosstab;
mod distfit;
mod distributions;
mod frequency;
mod hypothesis;
mod nonparametric;
mod normality;
mod outliers;
mod ptukey;
mod quantile;
mod roc;
pub mod spc;
mod survival;
pub mod timeseries;

use std::collections::BTreeMap;
use std::fmt;

pub use anova::{
    AnovaOptions, AnovaTable, AnovaTerm, GroupSummary, OneWayAnova, PairwiseComparison, PostHoc,
    PostHocMethod, PostHocOptions, RepeatedMeasuresAnova, Sphericity, SsType, anova_factorial,
    anova_one_way, anova_repeated, anova_welch, post_hoc,
};
pub use correlation::{
    CorMethod, CorOptions, CorrelationMatrix, NanPolicy, cor_test, correlation_matrix,
    partial_cor_test,
};
pub use crosstab::{
    Alternative, ContingencyTest, CrossTab, FisherExact, chi2_contingency, cramers_v, crosstab,
    fisher_exact, g_test,
};
pub use distfit::{
    ChiSquareGof, DistFit, DistFitOptions, DistKind, anderson_darling_test, chi_square_gof,
    fit_distribution, fit_mle, ks_test,
};
pub use distributions::Distribution;
pub use frequency::{
    BinRule, FrequencyTable, Histogram, HistogramOptions, count_categories, count_values,
    histogram, histogram_bin_edges,
};
pub use hypothesis::{
    CountSummary, HypothesisTest, LeveneCenter, PValues, SampleSummary, TestOptions, bartlett_test,
    binom_test, chisq_var_test, levene_test, poisson_test_one, poisson_test_two, prop_test_one,
    prop_test_two, t_test_one, t_test_paired, t_test_two, var_test, z_test_one, z_test_two,
};
pub use nonparametric::{
    Dunn, DunnComparison, PAdjust, RankTestOptions, dunn_test, friedman, kruskal_wallis,
    ks_test_two, mann_whitney, median_test, p_adjust, sign_test, wilcoxon_signed_rank,
};
pub use normality::{
    AndersonNormal, anderson_normal, dagostino_pearson, jarque_bera, kurtosis_test, lilliefors,
    shapiro_wilk, skew_test,
};
pub use outliers::{
    DixonLevel, DixonResult, EsdResult, EsdStep, GrubbsResult, GrubbsSide, ModifiedZResult,
    TukeyFences, dixon_q, generalized_esd, grubbs, grubbs_iterative, modified_z_score,
    tukey_fences,
};
pub use ptukey::{ptukey, qtukey};
pub use quantile::{QuantileType, quantile_sorted};
pub use roc::{Roc, RocComparison, RocOptions, roc, roc_test_delong};
pub use survival::{
    KaplanMeier, KmConfType, KmOptions, LogRankTest, SurvivalWeight, kaplan_meier,
    kaplan_meier_groups, log_rank_test,
};

use crate::fit::student_t_quantile;

/// Why a statistics function rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum StatsError {
    /// The caller cancelled the computation.
    Cancelled,
    /// The method needs more (finite) values than given.
    TooFewValues {
        /// Values needed.
        needed: usize,
        /// Finite values given.
        got: usize,
    },
    /// The method is only defined (or tabulated) up to a maximum sample size.
    TooManyValues {
        /// Largest supported sample size.
        max: usize,
        /// Values given.
        got: usize,
    },
    /// All values are equal, so the spread is zero and the statistic is undefined.
    ConstantData,
    /// Two inputs that must have equal lengths do not.
    LengthMismatch {
        /// Length of the first input.
        a: usize,
        /// Length of the second input.
        b: usize,
    },
    /// A parameter is out of range; the text names it and the allowed range.
    InvalidParameter(String),
    /// A value lies outside the support of the distribution (e.g. a negative value for a
    /// log-normal fit); the text says which.
    OutOfSupport(String),
    /// An iterative estimate did not converge; the text names it.
    NoConvergence(String),
}

impl fmt::Display for StatsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Cancelled."),
            StatsError::TooFewValues { needed, got } => {
                write!(f, "need at least {needed} values, got {got}")
            }
            StatsError::TooManyValues { max, got } => {
                write!(f, "supports at most {max} values, got {got}")
            }
            StatsError::ConstantData => f.write_str("all values are equal (zero spread)"),
            StatsError::LengthMismatch { a, b } => {
                write!(f, "inputs differ in length ({a} and {b})")
            }
            StatsError::InvalidParameter(msg)
            | StatsError::OutOfSupport(msg)
            | StatsError::NoConvergence(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for StatsError {}

/// Result of a hypothesis test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestResult {
    /// The test statistic (its meaning depends on the test).
    pub statistic: f64,
    /// p-value: probability of a statistic at least this extreme under the null hypothesis.
    /// NaN when the test has no p-value (e.g. a table lookup).
    pub p_value: f64,
    /// Significance level the decision was taken at.
    pub alpha: f64,
    /// Whether the null hypothesis is rejected at `alpha` (`p_value < alpha`). For normality
    /// tests this means "not normal".
    pub reject: bool,
}

impl TestResult {
    /// A result with the decision `p_value < alpha`.
    pub fn new(statistic: f64, p_value: f64, alpha: f64) -> Self {
        Self {
            statistic,
            p_value,
            alpha,
            reject: p_value < alpha,
        }
    }
}

/// Finite values of `values`, sorted ascending.
pub(crate) fn sorted_finite(values: &[f64]) -> Vec<f64> {
    let mut x: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sort_floats(&mut x);
    x
}

/// Sorts `x` in [`f64::total_cmp`] order. Long inputs use an LSD radix sort on the bit
/// patterns (`O(n)`); the result is identical to `x.sort_unstable_by(f64::total_cmp)`,
/// because that order is total and values equal in it have the same bits.
pub(crate) fn sort_floats(x: &mut [f64]) {
    const SIGN: u64 = 1 << 63;
    if x.len() < 4096 || x.is_sorted_by(|a, b| a.total_cmp(b).is_le()) {
        x.sort_unstable_by(f64::total_cmp);
        return;
    }
    // Unsigned order of these keys is the total order of the floats.
    let to_key = |v: f64| {
        let b = v.to_bits();
        if b & SIGN != 0 { !b } else { b | SIGN }
    };
    let from_key = |k: u64| f64::from_bits(if k & SIGN != 0 { k & !SIGN } else { !k });
    let mut keys: Vec<u64> = x.iter().map(|&v| to_key(v)).collect();
    let mut buf = vec![0u64; keys.len()];
    for shift in (0..64).step_by(16) {
        let digit = |k: u64| ((k >> shift) & 0xFFFF) as usize;
        let mut count = vec![0usize; 1 << 16];
        for &k in &keys {
            count[digit(k)] += 1;
        }
        if count[digit(keys[0])] == keys.len() {
            continue;
        }
        let mut sum = 0;
        for c in &mut count {
            let here = *c;
            *c = sum;
            sum += here;
        }
        for &k in &keys {
            let d = digit(k);
            buf[count[d]] = k;
            count[d] += 1;
        }
        std::mem::swap(&mut keys, &mut buf);
    }
    for (v, k) in x.iter_mut().zip(keys) {
        *v = from_key(k);
    }
}

/// Fails unless `0 < alpha < 1`.
pub(crate) fn check_alpha(alpha: f64) -> Result<(), StatsError> {
    if alpha > 0.0 && alpha < 1.0 {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "significance level alpha must be in (0, 1), got {alpha}"
        )))
    }
}

/// Mean and central moments of a sample, see [`central_moments`].
///
/// The moments are of `(x − mean)/scale`, with `scale` a power of two near the largest
/// deviation, so that `m₄` does not overflow for values around 1e200 (like [`describe`]).
/// Moment ratios (skewness, kurtosis) are scale-free and use the fields directly.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moments {
    pub mean: f64,
    /// Power of two the deviations were divided by (exact, 1 for ordinary data).
    pub scale: f64,
    /// `m₂, m₃, m₄` (divided by `n`) of the scaled deviations.
    pub m2: f64,
    pub m3: f64,
    pub m4: f64,
}

impl Moments {
    /// Population standard deviation `√m₂` in the units of the data.
    pub fn sd_pop(&self) -> f64 {
        self.m2.sqrt() * self.scale
    }

    /// Sample standard deviation (divisor `n − 1`) in the units of the data.
    pub fn sd_sample(&self, n: usize) -> f64 {
        let nf = n as f64;
        (self.m2 * nf / (nf - 1.0)).sqrt() * self.scale
    }

    /// `m₃ / m₂^{3/2}` (moment skewness `√b₁`).
    pub fn skewness(&self) -> f64 {
        self.m3 / self.m2.powf(1.5)
    }

    /// `m₄ / m₂²` (moment kurtosis `b₂`).
    pub fn kurtosis(&self) -> f64 {
        self.m4 / (self.m2 * self.m2)
    }
}

/// Mean and central moments `m₂, m₃, m₄` (divided by `n`) of `x` (non-empty).
pub(crate) fn central_moments(x: &[f64]) -> Moments {
    let nf = x.len() as f64;
    let mut s = NeumaierSum::default();
    for &v in x {
        s.add(v);
    }
    let mut mean = s.total() / nf;
    if !mean.is_finite() && x.iter().all(|v| v.is_finite()) {
        // Σx overflowed (values near f64::MAX); Σ(x/n) does not.
        let mut s = NeumaierSum::default();
        x.iter().for_each(|v| s.add(v / nf));
        mean = s.total();
    }
    let dev = x.iter().fold(0.0f64, |m, &v| m.max((v - mean).abs()));
    let scale = if dev > 0.0 && dev.is_finite() {
        2f64.powi((dev.log2().ceil() as i32).min(1023))
    } else {
        1.0
    };
    let mut acc = [NeumaierSum::default(); 4];
    for &v in x {
        let d = (v - mean) / scale;
        let d2 = d * d;
        for (s, t) in acc.iter_mut().zip([d, d2, d2 * d, d2 * d2]) {
            s.add(t);
        }
    }
    let [s1, s2, s3, s4] = acc.map(|s| s.total());
    Moments {
        mean,
        scale,
        m2: ((s2 - s1 * s1 / nf) / nf).max(0.0),
        m3: s3 / nf,
        m4: s4 / nf,
    }
}

#[cfg(test)]
pub(crate) fn assert_close(got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol * want.abs().max(1.0),
        "got {got}, want {want} (tol {tol})"
    );
}

/// Compensated (Neumaier) summation.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NeumaierSum {
    sum: f64,
    comp: f64,
}

impl NeumaierSum {
    /// Adds `v` to the sum.
    pub(crate) fn add(&mut self, v: f64) {
        let t = self.sum + v;
        if self.sum.abs() >= v.abs() {
            self.comp += (self.sum - t) + v;
        } else {
            self.comp += (v - t) + self.sum;
        }
        self.sum = t;
    }

    /// The compensated total.
    pub(crate) fn total(&self) -> f64 {
        self.sum + self.comp
    }
}

/// What [`describe`] computes beyond the fixed set of statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct DescribeOptions {
    /// Percentiles to report, in percent (0–100). Default P1, P5, P10, P90, P95, P99.
    pub percentiles: Vec<f64>,
    /// Quantile definition for median, quartiles and percentiles. Default R type 7.
    pub quantile: QuantileType,
    /// Confidence level of the interval for the mean, e.g. 0.95.
    pub confidence: f64,
    /// Whether to compute the mode(s) (exact repeated values; useful for discrete data).
    pub modes: bool,
}

impl Default for DescribeOptions {
    fn default() -> Self {
        Self {
            percentiles: vec![1.0, 5.0, 10.0, 90.0, 95.0, 99.0],
            quantile: QuantileType::R7,
            confidence: 0.95,
            modes: false,
        }
    }
}

/// Descriptive statistics of one sample, as returned by [`describe`].
#[derive(Clone, Debug, PartialEq)]
pub struct Describe {
    /// Number of finite values used.
    pub n: usize,
    /// Number of skipped values (NaN or infinite).
    pub missing: usize,
    /// Arithmetic mean.
    pub mean: f64,
    /// Sample standard deviation (`n − 1` denominator).
    pub sd: f64,
    /// Standard error of the mean, `sd / √n`.
    pub se: f64,
    /// Sample variance (`n − 1` denominator).
    pub variance: f64,
    /// Sum of the values.
    pub sum: f64,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// `max − min`.
    pub range: f64,
    /// Median (50 % quantile).
    pub median: f64,
    /// First quartile (25 % quantile).
    pub q1: f64,
    /// Third quartile (75 % quantile).
    pub q3: f64,
    /// Interquartile range `q3 − q1`.
    pub iqr: f64,
    /// Requested percentiles as `(percent, value)` pairs, in the order of
    /// [`DescribeOptions::percentiles`].
    pub percentiles: Vec<(f64, f64)>,
    /// Sample-adjusted skewness `G₁` (see the module docs; NaN for n < 3 or zero variance).
    pub skewness: f64,
    /// Sample-adjusted excess kurtosis `G₂` (see the module docs; NaN for n < 4 or zero
    /// variance).
    pub kurtosis: f64,
    /// Coefficient of variation `sd / mean`.
    pub cv: f64,
    /// Geometric mean, `None` unless all values are positive.
    pub geometric_mean: Option<f64>,
    /// Harmonic mean, `None` unless all values are positive.
    pub harmonic_mean: Option<f64>,
    /// Most frequent values in ascending order, if [`DescribeOptions::modes`] was set. Empty
    /// when no value occurs more than once.
    pub modes: Option<Vec<f64>>,
    /// Mean absolute deviation from the mean, `Σ|xᵢ − x̄| / n`.
    pub mean_abs_dev: f64,
    /// Confidence level of [`Describe::ci_low`]/[`Describe::ci_high`].
    pub ci_level: f64,
    /// Lower limit of the Student-t confidence interval of the mean (NaN for n < 2).
    pub ci_low: f64,
    /// Upper limit of the Student-t confidence interval of the mean (NaN for n < 2).
    pub ci_high: f64,
}

/// Descriptive statistics of `values`, skipping NaN and infinite values.
pub fn describe(values: &[f64], opts: &DescribeOptions) -> Describe {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    let missing = values.len() - sorted.len();
    sort_floats(&mut sorted);
    describe_sorted(&sorted, missing, opts)
}

/// [`describe`] for an ascending sample of finite values.
fn describe_sorted(x: &[f64], missing: usize, opts: &DescribeOptions) -> Describe {
    let n = x.len();
    let nf = n as f64;
    let nan = f64::NAN;

    let mut sum = NeumaierSum::default();
    let mut log_sum = NeumaierSum::default();
    let mut inv_sum = NeumaierSum::default();
    let positive = n > 0 && x[0] > 0.0;
    for &v in x {
        sum.add(v);
        if positive {
            log_sum.add(v.ln());
            inv_sum.add(1.0 / v);
        }
    }
    let sum = sum.total();
    // Σx/n can round outside [min, max] (three times 0.1 gives 0.10000000000000002), which
    // made constant samples look spread (SD > 0, finite skewness).
    let mean = if n > 0 {
        let mean = if sum.is_finite() {
            sum / nf
        } else {
            // Σx overflowed (values near f64::MAX); Σ(x/n) does not.
            let mut s = NeumaierSum::default();
            x.iter().for_each(|v| s.add(v / nf));
            s.total()
        };
        mean.clamp(x[0], x[n - 1])
    } else {
        nan
    };

    // Σd, Σd², Σd³, Σd⁴, Σ|d| with d = (x − mean)/k: dividing by a power of two k near the
    // largest deviation keeps d⁴ from overflowing for huge values (the SD of [1e200, 2e200,
    // 3e200] was ∞) and is exact, so ordinary data give the same bits as without it.
    let dev = if n > 0 {
        (x[0] - mean).abs().max((x[n - 1] - mean).abs())
    } else {
        nan
    };
    let k = if dev > 0.0 && dev.is_finite() {
        2f64.powi((dev.log2().ceil() as i32).min(1023))
    } else {
        1.0
    };
    let mut acc = [NeumaierSum::default(); 5];
    for &v in x {
        let d = (v - mean) / k;
        let d2 = d * d;
        for (s, t) in acc.iter_mut().zip([d, d2, d2 * d, d2 * d2, d.abs()]) {
            s.add(t);
        }
    }
    let [s1, s2, s3, s4, sa] = acc.map(|s| s.total());
    let ss = (s2 - s1 * s1 / nf).max(0.0);
    let scaled_variance = if n >= 2 { ss / (nf - 1.0) } else { nan };
    let variance = scaled_variance * k * k;
    let sd = scaled_variance.sqrt() * k;
    let se = sd / nf.sqrt();
    let sa = sa * k;

    // Scale-free moment ratios from the scaled sums.
    let m2 = ss / nf;
    let skewness = if n >= 3 && m2 > 0.0 {
        let g1 = (s3 / nf) / m2.powf(1.5);
        g1 * (nf * (nf - 1.0)).sqrt() / (nf - 2.0)
    } else {
        nan
    };
    let kurtosis = if n >= 4 && m2 > 0.0 {
        let g2 = (s4 / nf) / (m2 * m2) - 3.0;
        ((nf + 1.0) * g2 + 6.0) * (nf - 1.0) / ((nf - 2.0) * (nf - 3.0))
    } else {
        nan
    };

    let q = |p: f64| quantile_sorted(x, p, opts.quantile);
    let (min, max) = if n > 0 { (x[0], x[n - 1]) } else { (nan, nan) };
    let (q1, q3) = (q(0.25), q(0.75));
    let half_width = if n >= 2 {
        student_t_quantile(0.5 + opts.confidence / 2.0, nf - 1.0) * se
    } else {
        nan
    };

    Describe {
        n,
        missing,
        mean,
        sd,
        se,
        variance,
        sum,
        min,
        max,
        range: max - min,
        median: q(0.5),
        q1,
        q3,
        iqr: q3 - q1,
        percentiles: opts
            .percentiles
            .iter()
            .map(|&p| (p, q(p / 100.0)))
            .collect(),
        skewness,
        kurtosis,
        cv: sd / mean,
        geometric_mean: positive.then(|| (log_sum.total() / nf).exp()),
        harmonic_mean: positive.then(|| nf / inv_sum.total()),
        modes: opts.modes.then(|| modes_sorted(x)),
        mean_abs_dev: if n > 0 { sa / nf } else { nan },
        ci_level: opts.confidence,
        ci_low: mean - half_width,
        ci_high: mean + half_width,
    }
}

/// Values of maximal multiplicity (> 1) in an ascending sample.
fn modes_sorted(x: &[f64]) -> Vec<f64> {
    let mut best = 1;
    let mut modes = Vec::new();
    for run in x.chunk_by(|a, b| a == b) {
        if run.len() > best {
            best = run.len();
            modes.clear();
        }
        if run.len() == best && best > 1 {
            modes.push(run[0]);
        }
    }
    modes
}

/// Statistics per row across `columns` ("Statistics on Rows").
///
/// Row `i` takes `columns[c][i]` from every column; columns shorter than the longest one
/// count as missing in the rows they do not reach. Returns one [`Describe`] per row of the
/// longest column.
pub fn describe_rows(columns: &[&[f64]], opts: &DescribeOptions) -> Vec<Describe> {
    let rows = columns.iter().map(|c| c.len()).max().unwrap_or(0);
    let mut row = Vec::with_capacity(columns.len());
    (0..rows)
        .map(|i| {
            row.clear();
            row.extend(
                columns
                    .iter()
                    .map(|c| c.get(i).copied().unwrap_or(f64::NAN)),
            );
            describe(&row, opts)
        })
        .collect()
}

/// Statistics per group: `values[i]` belongs to the group `groups[i]`.
///
/// Groups are returned in ascending key order (works for numeric group indices and for
/// text labels alike). If the slices differ in length the extra entries of the longer one
/// are ignored.
pub fn describe_groups<K: Ord + Clone>(
    values: &[f64],
    groups: &[K],
    opts: &DescribeOptions,
) -> Vec<(K, Describe)> {
    let mut map: BTreeMap<&K, Vec<f64>> = BTreeMap::new();
    for (v, k) in values.iter().zip(groups) {
        map.entry(k).or_default().push(*v);
    }
    map.into_iter()
        .map(|(k, v)| (k.clone(), describe(&v, opts)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The radix sort gives bit for bit what the comparison sort gives: signed zeros,
    /// subnormals, infinities, NaN of both signs, duplicates, sorted and reversed input.
    #[test]
    fn radix_sort_matches_comparison_sort() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state
        };
        let special = [
            0.0,
            -0.0,
            f64::MIN_POSITIVE / 4.0,
            -f64::MIN_POSITIVE / 4.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -f64::NAN,
            f64::MAX,
            f64::MIN,
            1.0,
            -1.0,
        ];
        let random: Vec<f64> = (0..20_000)
            .map(|i| match i % 4 {
                0 => f64::from_bits(next()),
                1 => special[(next() % 12) as usize],
                2 => (next() % 1000) as f64 - 500.0,
                _ => (next() >> 11) as f64 * 1e-300,
            })
            .collect();
        let ascending: Vec<f64> = (0..10_000).map(|i| f64::from(i) * 0.5).collect();
        let descending: Vec<f64> = ascending.iter().rev().copied().collect();
        let narrow: Vec<f64> = (0..10_000)
            .map(|i| 1.0 + f64::from(i % 7) * 1e-15)
            .collect();
        for data in [random, ascending, descending, narrow] {
            let mut want = data.clone();
            want.sort_unstable_by(f64::total_cmp);
            let mut got = data;
            sort_floats(&mut got);
            let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&got), bits(&want));
        }
    }
}
