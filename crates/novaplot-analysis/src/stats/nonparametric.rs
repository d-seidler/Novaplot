//! Nonparametric (rank) tests (STA-05), following the conventions of R's `stats` package.
//!
//! | Function | R |
//! |---|---|
//! | [`wilcoxon_signed_rank`] (one sample, paired) | `wilcox.test(x, y, paired = TRUE)` |
//! | [`mann_whitney`] (Wilcoxon rank-sum) | `wilcox.test(x, y)` |
//! | [`sign_test`] | `binom.test` on the signs (`BSDA::SIGN.test`) |
//! | [`kruskal_wallis`] | `kruskal.test` |
//! | [`dunn_test`] | `FSA::dunnTest` (two-sided z tests on mean ranks) |
//! | [`friedman`] | `friedman.test` |
//! | [`ks_test_two`] | `ks.test(x, y)` |
//! | [`median_test`] | `scipy.stats.median_test` |
//! | [`p_adjust`] | `p.adjust` |
//!
//! The Wilcoxon tests are exact (null distribution enumerated) for fewer than 50 values
//! without ties (and, for the signed-rank test, without zero differences), and otherwise
//! use the normal approximation with tie correction and, by default, continuity
//! correction, exactly as `wilcox.test`. Both report the Hodges–Lehmann estimate and its
//! confidence interval (`conf.int = TRUE`). NaN and ±∞ are dropped per sample (per pair for
//! paired data).

use statrs::distribution::{Binomial, ChiSquared, ContinuousCDF, DiscreteCDF, Normal};

use super::anova::p_adjust_holm;
use super::{
    Alternative, HypothesisTest, PValues, SampleSummary, StatsError, TestOptions, central_moments,
    check_alpha, chi2_contingency, distfit::kolmogorov_limit_sf,
};

/// Options of the rank tests in this module.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankTestOptions {
    /// Alternative of [`HypothesisTest::p_value`] and the confidence interval. Default
    /// two-sided.
    pub alternative: Alternative,
    /// Confidence level of the interval, in (0, 1). Default 0.95.
    pub conf_level: f64,
    /// Location (shift) under the null hypothesis: the median of `x` (or of `x − y`,
    /// paired) or the shift of `x` against `y`. Default 0. Ignored by [`ks_test_two`].
    pub mu: f64,
    /// Exact null distribution: `None` (default) decides like R (fewer than 50 values per
    /// sample, or `m·n < 10000` for [`ks_test_two`]); with ties (or zero differences) the
    /// normal approximation is always used.
    pub exact: Option<bool>,
    /// Continuity correction of the normal approximation. Default true. Ignored by
    /// [`ks_test_two`].
    pub correct: bool,
}

impl Default for RankTestOptions {
    fn default() -> Self {
        Self {
            alternative: Alternative::TwoSided,
            conf_level: 0.95,
            mu: 0.0,
            exact: None,
            correct: true,
        }
    }
}

impl RankTestOptions {
    /// Options with the given alternative and defaults otherwise.
    pub fn alternative(alternative: Alternative) -> Self {
        Self {
            alternative,
            ..Self::default()
        }
    }
}

fn check_conf(conf: f64) -> Result<(), StatsError> {
    check_alpha(conf).map_err(|_| {
        StatsError::InvalidParameter(format!("confidence level must be in (0, 1), got {conf}"))
    })
}

pub(crate) fn std_normal() -> Normal {
    Normal::new(0.0, 1.0).expect("valid standard normal")
}

/// Mean and SD summary of a sample (as in the parametric tests).
pub(crate) fn summarize(x: &[f64], missing: usize) -> SampleSummary {
    let n = x.len();
    let (mean, sd) = if n == 0 {
        (f64::NAN, f64::NAN)
    } else {
        let mo = central_moments(x);
        (mo.mean, if n > 1 { mo.sd_sample(n) } else { f64::NAN })
    };
    SampleSummary {
        n,
        missing,
        mean,
        sd,
    }
}

fn finite(x: &[f64]) -> Vec<f64> {
    x.iter().copied().filter(|v| v.is_finite()).collect()
}

/// Midranks (average ranks of ties, 1-based) of `x` and the sizes of its tie groups
/// (only groups of 2 or more).
pub(crate) fn ranks(x: &[f64]) -> (Vec<f64>, Vec<usize>) {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; x.len()];
    let mut ties = Vec::new();
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && x[order[j]] == x[order[i]] {
            j += 1;
        }
        let avg = (i + 1 + j) as f64 / 2.0;
        for &k in &order[i..j] {
            r[k] = avg;
        }
        if j - i > 1 {
            ties.push(j - i);
        }
        i = j;
    }
    (r, ties)
}

/// `Σ (t³ − t)` over tie groups.
fn tie_sum(ties: &[usize]) -> f64 {
    ties.iter().map(|&t| (t * t * t - t) as f64).sum()
}

/// Median of a non-empty slice (sorts a copy).
fn median(x: &[f64]) -> f64 {
    let mut s = x.to_vec();
    s.sort_unstable_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        0.5 * (s[n / 2 - 1] + s[n / 2])
    }
}

/// R's `sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Number of subsets of `{1, …, n}` with sum `s`, for `s = 0 … n(n+1)/2`: the null
/// distribution of the signed-rank statistic `V` times `2ⁿ`.
pub(crate) fn signrank_counts(n: usize) -> Vec<f64> {
    let max = n * (n + 1) / 2;
    let mut c = vec![0.0; max + 1];
    c[0] = 1.0;
    for k in 1..=n {
        for s in (k..=k * (k + 1) / 2).rev() {
            c[s] += c[s - k];
        }
    }
    c
}

/// Number of ways the rank-sum statistic `W = U` (Mann–Whitney) takes the value `u`, for
/// `u = 0 … m·n` (`m` values in the first sample): the null distribution times
/// `C(m + n, m)`.
pub(crate) fn wilcox_counts(m: usize, n: usize) -> Vec<f64> {
    // dp[j][u]: ways to pick j of the elements seen so far with U-contribution u; the
    // element t (1-based) picked as j-th contributes t − j (unpicked elements before it).
    let max = m * n;
    let mut dp = vec![vec![0.0; max + 1]; m + 1];
    dp[0][0] = 1.0;
    for t in 1..=m + n {
        for j in (1..=m.min(t)).rev() {
            let shift = t - j;
            if shift > n {
                continue;
            }
            let (lo, hi) = dp.split_at_mut(j);
            for u in (shift..=max).rev() {
                hi[0][u] += lo[j - 1][u - shift];
            }
        }
    }
    dp.swap_remove(m)
}

/// `P(X ≤ q)` of a distribution given by counts on `0, 1, …`.
fn cdf_counts(c: &[f64], q: f64) -> f64 {
    if q < 0.0 {
        return 0.0;
    }
    let total: f64 = c.iter().sum();
    let k = (q.floor() as usize).min(c.len() - 1);
    c[..=k].iter().sum::<f64>() / total
}

/// Quantile of a symmetric discrete distribution given by counts, like R's
/// `qsignrank`/`qwilcox` (smallest q with `P(X ≤ q) ≥ x`, with R's fuzz).
fn quantile_counts(c: &[f64], x: f64) -> usize {
    let total: f64 = c.iter().sum();
    let max = c.len() - 1;
    let mut p = 0.0;
    if x <= 0.5 {
        let x = x - 10.0 * f64::EPSILON;
        for (q, v) in c.iter().enumerate() {
            p += v / total;
            if p >= x {
                return q;
            }
        }
        max
    } else {
        let x = 1.0 - x + 10.0 * f64::EPSILON;
        for (q, v) in c.iter().enumerate() {
            p += v / total;
            if p > x {
                return max - q;
            }
        }
        0
    }
}

/// p-values of a normal-approximation rank test: `z0` is the centred statistic, `sigma`
/// its SD; with `correct` the continuity correction of each alternative (as R).
fn normal_p(z0: f64, sigma: f64, correct: bool) -> PValues {
    let nd = std_normal();
    let c = if correct { 0.5 } else { 0.0 };
    let z2 = (z0 - sign(z0) * c) / sigma;
    PValues {
        two_sided: (2.0 * nd.cdf(z2).min(nd.sf(z2))).min(1.0),
        less: nd.cdf((z0 + c) / sigma),
        greater: nd.sf((z0 - c) / sigma),
    }
}

/// Continuity correction of the alternative (R's `CORRECTION`).
fn correction(alt: Alternative, z: f64, correct: bool) -> f64 {
    if !correct {
        return 0.0;
    }
    match alt {
        Alternative::TwoSided => sign(z) * 0.5,
        Alternative::Greater => 0.5,
        Alternative::Less => -0.5,
    }
}

/// Root of the decreasing step function `w(d) − zq` on `[lo, hi]` like R's `root` in
/// `wilcox.test` (the ends when the function does not change sign).
fn root(w: &dyn Fn(f64) -> f64, lo: f64, hi: f64, w_lo: f64, w_hi: f64, zq: f64) -> f64 {
    if w_lo - zq <= 0.0 {
        return lo;
    }
    if w_hi - zq >= 0.0 {
        return hi;
    }
    let (mut a, mut b) = (lo, hi);
    for _ in 0..200 {
        let mid = 0.5 * (a + b);
        if mid <= a || mid >= b {
            break;
        }
        if w(mid) - zq > 0.0 {
            a = mid;
        } else {
            b = mid;
        }
    }
    0.5 * (a + b)
}

/// Asymptotic Hodges–Lehmann estimate and interval of `wilcox.test` (`correct = TRUE`
/// branch): `w` is the standardized statistic as a function of the shift. Returns the
/// estimate, the interval and the achieved confidence level.
fn asymptotic_ci(
    w: &dyn Fn(f64) -> f64,
    lo: f64,
    hi: f64,
    fallback: f64,
    opts: &RankTestOptions,
) -> (f64, (f64, f64), f64) {
    let nd = std_normal();
    let qn = |p: f64| nd.inverse_cdf(p);
    let (w_lo, w_hi) = (w(lo), w(hi));
    let mut alpha = 1.0 - opts.conf_level;
    let ci = match opts.alternative {
        Alternative::TwoSided => {
            while alpha < 1.0
                && (w_lo - qn(1.0 - alpha / 2.0) < 0.0 || w_hi - qn(alpha / 2.0) > 0.0)
            {
                alpha *= 2.0;
            }
            if alpha < 1.0 {
                (
                    root(w, lo, hi, w_lo, w_hi, qn(1.0 - alpha / 2.0)),
                    root(w, lo, hi, w_lo, w_hi, qn(alpha / 2.0)),
                )
            } else {
                (fallback, fallback)
            }
        }
        Alternative::Greater => {
            while alpha < 1.0 && w_lo - qn(1.0 - alpha) < 0.0 {
                alpha *= 2.0;
            }
            let l = if alpha < 1.0 {
                root(w, lo, hi, w_lo, w_hi, qn(1.0 - alpha))
            } else {
                fallback
            };
            (l, f64::INFINITY)
        }
        Alternative::Less => {
            while alpha < 1.0 && w_hi - qn(alpha) > 0.0 {
                alpha *= 2.0;
            }
            let u = if alpha < 1.0 {
                root(w, lo, hi, w_lo, w_hi, qn(alpha))
            } else {
                fallback
            };
            (f64::NEG_INFINITY, u)
        }
    };
    let estimate = root(w, lo, hi, w_lo, w_hi, 0.0);
    (estimate, ci, 1.0 - alpha.min(1.0))
}

/// Exact interval from sorted pairwise statistics `diffs` (Walsh averages or differences)
/// and the quantile `qu` of the statistic, like `wilcox.test` (`total` = number of diffs).
fn exact_ci(diffs: &[f64], c: &[f64], alt: Alternative, conf: f64) -> (f64, f64) {
    let alpha = 1.0 - conf;
    let total = diffs.len();
    let q = |p: f64| quantile_counts(c, p).max(1);
    match alt {
        Alternative::TwoSided => {
            let qu = q(alpha / 2.0);
            let ql = total - qu;
            (diffs[qu - 1], diffs[ql])
        }
        Alternative::Greater => (diffs[q(alpha) - 1], f64::INFINITY),
        Alternative::Less => {
            let ql = total - q(alpha);
            (f64::NEG_INFINITY, diffs[ql])
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rank_test(
    method: &'static str,
    statistic: f64,
    p_values: PValues,
    estimate: f64,
    conf_int: (f64, f64),
    conf_level: f64,
    samples: Vec<SampleSummary>,
    opts: &RankTestOptions,
) -> HypothesisTest {
    HypothesisTest {
        method,
        statistic,
        df: Vec::new(),
        p_values,
        alternative: opts.alternative,
        p_value: p_values.get(opts.alternative),
        null_value: opts.mu,
        estimate,
        conf_level,
        conf_int: Some(conf_int),
        effect_size: None,
        samples,
        counts: Vec::new(),
    }
}

/// Complete pairs of `x` and `y`, the number of dropped pairs.
fn pairs(x: &[f64], y: &[f64]) -> Result<(Vec<f64>, Vec<f64>, usize), StatsError> {
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch {
            a: x.len(),
            b: y.len(),
        });
    }
    let (xs, ys): (Vec<f64>, Vec<f64>) = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (*a, *b))
        .unzip();
    let missing = x.len() - xs.len();
    Ok((xs, ys, missing))
}

/// Wilcoxon signed-rank test, like R `wilcox.test(x, mu = mu, conf.int = TRUE)` or, with
/// `y`, `wilcox.test(x, y, paired = TRUE, …)` on the differences `x − y`.
///
/// Zero differences `x − μ` are dropped. The statistic is `V`, the sum of the ranks of
/// `|x − μ|` over the positive differences. Exact (enumerated) p-values and the exact
/// interval of the Walsh averages are used with fewer than 50 values and no ties or zeros
/// (unless [`RankTestOptions::exact`] says otherwise); otherwise the normal approximation
/// with variance `n(n+1)(2n+1)/24 − Σ(t³ − t)/48` and R's asymptotic interval. The estimate
/// is the (pseudo)median (Hodges–Lehmann). Needs one non-zero difference.
pub fn wilcoxon_signed_rank(
    x: &[f64],
    y: Option<&[f64]>,
    opts: &RankTestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts.conf_level)?;
    let (d, samples) = match y {
        Some(y) => {
            let (xs, ys, missing) = pairs(x, y)?;
            let d: Vec<f64> = xs.iter().zip(&ys).map(|(a, b)| a - b).collect();
            (d, vec![summarize(&xs, missing), summarize(&ys, missing)])
        }
        None => {
            let xs = finite(x);
            let s = summarize(&xs, x.len() - xs.len());
            (xs, vec![s])
        }
    };
    let mu = opts.mu;
    let shifted: Vec<f64> = d.iter().map(|v| v - mu).collect();
    let zeroes = shifted.contains(&0.0);
    // R drops the zeros (also from the data the interval is computed on).
    let x: Vec<f64> = shifted
        .iter()
        .filter(|&&v| v != 0.0)
        .map(|v| v + mu)
        .collect();
    let n = x.len();
    if n == 0 {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    let nf = n as f64;
    let abs: Vec<f64> = x.iter().map(|v| (v - mu).abs()).collect();
    let (r, ties) = ranks(&abs);
    let v: f64 = r
        .iter()
        .zip(&x)
        .filter(|(_, xv)| **xv > mu)
        .map(|(r, _)| r)
        .sum();
    let exact = opts.exact.unwrap_or(n < 50) && ties.is_empty() && !zeroes;
    if exact {
        let c = signrank_counts(n);
        let less = cdf_counts(&c, v);
        let greater = 1.0 - cdf_counts(&c, v - 1.0);
        let two_sided = if v > nf * (nf + 1.0) / 4.0 {
            greater
        } else {
            less
        };
        let p_values = PValues {
            two_sided: (2.0 * two_sided).min(1.0),
            less,
            greater,
        };
        let mut walsh = Vec::with_capacity(n * (n + 1) / 2);
        for i in 0..n {
            for j in i..n {
                walsh.push((x[i] + x[j]) / 2.0);
            }
        }
        walsh.sort_unstable_by(f64::total_cmp);
        let ci = exact_ci(&walsh, &c, opts.alternative, opts.conf_level);
        return Ok(rank_test(
            "Wilcoxon signed rank exact test",
            v,
            p_values,
            median(&walsh),
            ci,
            opts.conf_level,
            samples,
            opts,
        ));
    }
    let sigma = (nf * (nf + 1.0) * (2.0 * nf + 1.0) / 24.0 - tie_sum(&ties) / 48.0).sqrt();
    if sigma == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let p_values = normal_p(v - nf * (nf + 1.0) / 4.0, sigma, opts.correct);
    let w = |shift: f64| {
        let xd: Vec<f64> = x.iter().map(|v| v - shift).filter(|&v| v != 0.0).collect();
        let nx = xd.len() as f64;
        let abs: Vec<f64> = xd.iter().map(|v| v.abs()).collect();
        let (dr, ties) = ranks(&abs);
        let zd = dr
            .iter()
            .zip(&xd)
            .filter(|(_, v)| **v > 0.0)
            .map(|(r, _)| r)
            .sum::<f64>()
            - nx * (nx + 1.0) / 4.0;
        let s = (nx * (nx + 1.0) * (2.0 * nx + 1.0) / 24.0 - tie_sum(&ties) / 48.0).sqrt();
        (zd - correction(opts.alternative, zd, opts.correct)) / s
    };
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let (estimate, ci, level) = asymptotic_ci(&w, lo, hi, median(&x), opts);
    Ok(rank_test(
        if opts.correct {
            "Wilcoxon signed rank test with continuity correction"
        } else {
            "Wilcoxon signed rank test"
        },
        v,
        p_values,
        estimate,
        ci,
        level,
        samples,
        opts,
    ))
}

/// Mann–Whitney U / Wilcoxon rank-sum test of a shift `μ` of `x` against `y`, like R
/// `wilcox.test(x, y, mu = mu, conf.int = TRUE)`.
///
/// The statistic is `W = Σ rank(xᵢ − μ) − m(m+1)/2` (the Mann–Whitney U of `x`) in the
/// pooled sample. Exact p-values and the exact interval of the differences `xᵢ − yⱼ` are
/// used with fewer than 50 values per sample and no ties (unless
/// [`RankTestOptions::exact`] says otherwise), otherwise the normal approximation with
/// variance `mn/12 ((m+n+1) − Σ(t³ − t)/((m+n)(m+n−1)))`. The estimate is the
/// Hodges–Lehmann "difference in location". Needs a value per sample.
pub fn mann_whitney(
    x: &[f64],
    y: &[f64],
    opts: &RankTestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts.conf_level)?;
    let (xs, ys) = (finite(x), finite(y));
    for s in [&xs, &ys] {
        if s.is_empty() {
            return Err(StatsError::TooFewValues { needed: 1, got: 0 });
        }
    }
    let samples = vec![
        summarize(&xs, x.len() - xs.len()),
        summarize(&ys, y.len() - ys.len()),
    ];
    let (m, n) = (xs.len(), ys.len());
    let (mf, nf) = (m as f64, n as f64);
    let mu = opts.mu;
    let pooled: Vec<f64> = xs
        .iter()
        .map(|v| v - mu)
        .chain(ys.iter().copied())
        .collect();
    let (r, ties) = ranks(&pooled);
    let w = r[..m].iter().sum::<f64>() - mf * (mf + 1.0) / 2.0;
    let exact = opts.exact.unwrap_or(m < 50 && n < 50) && ties.is_empty();
    if exact {
        let c = wilcox_counts(m, n);
        let less = cdf_counts(&c, w);
        let greater = 1.0 - cdf_counts(&c, w - 1.0);
        let two = if w > mf * nf / 2.0 { greater } else { less };
        let p_values = PValues {
            two_sided: (2.0 * two).min(1.0),
            less,
            greater,
        };
        let mut diffs: Vec<f64> = xs
            .iter()
            .flat_map(|a| ys.iter().map(move |b| a - b))
            .collect();
        diffs.sort_unstable_by(f64::total_cmp);
        let ci = exact_ci(&diffs, &c, opts.alternative, opts.conf_level);
        return Ok(rank_test(
            "Wilcoxon rank sum exact test",
            w,
            p_values,
            median(&diffs),
            ci,
            opts.conf_level,
            samples,
            opts,
        ));
    }
    let big_n = mf + nf;
    let var_of =
        |ties: &[usize]| mf * nf / 12.0 * ((big_n + 1.0) - tie_sum(ties) / (big_n * (big_n - 1.0)));
    let sigma = var_of(&ties).sqrt();
    if sigma == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let p_values = normal_p(w - mf * nf / 2.0, sigma, opts.correct);
    let wfun = |shift: f64| {
        let pooled: Vec<f64> = xs
            .iter()
            .map(|v| v - shift)
            .chain(ys.iter().copied())
            .collect();
        let (dr, ties) = ranks(&pooled);
        let dz = dr[..m].iter().sum::<f64>() - mf * (mf + 1.0) / 2.0 - mf * nf / 2.0;
        (dz - correction(opts.alternative, dz, opts.correct)) / var_of(&ties).sqrt()
    };
    let min_max = |s: &[f64]| {
        s.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
                (a.min(v), b.max(v))
            })
    };
    let ((xmin, xmax), (ymin, ymax)) = (min_max(&xs), min_max(&ys));
    let fallback = median(&xs) - median(&ys);
    let (estimate, ci, level) = asymptotic_ci(&wfun, xmin - ymax, xmax - ymin, fallback, opts);
    Ok(rank_test(
        if opts.correct {
            "Wilcoxon rank sum test with continuity correction"
        } else {
            "Wilcoxon rank sum test"
        },
        w,
        p_values,
        estimate,
        ci,
        level,
        samples,
        opts,
    ))
}

/// Sign test of the median of `x` (or of `x − y` with `y`, paired) against
/// [`RankTestOptions::mu`]: the exact binomial test (`binom.test(S, n, 0.5)`) of the
/// number `S` of values above `μ` among the `n` values different from `μ`.
///
/// The estimate is the sample median (of the differences) and the interval the
/// distribution-free order-statistic interval `[x₍ₖ₎, x₍ₙ₋ₖ₊₁₎]` with the largest `k` whose
/// coverage is at least the confidence level (conservative; `BSDA::SIGN.test` interpolates
/// between order statistics instead). `exact` and `correct` are ignored.
pub fn sign_test(
    x: &[f64],
    y: Option<&[f64]>,
    opts: &RankTestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts.conf_level)?;
    let (d, samples) = match y {
        Some(y) => {
            let (xs, ys, missing) = pairs(x, y)?;
            let d: Vec<f64> = xs.iter().zip(&ys).map(|(a, b)| a - b).collect();
            (d, vec![summarize(&xs, missing), summarize(&ys, missing)])
        }
        None => {
            let xs = finite(x);
            let s = summarize(&xs, x.len() - xs.len());
            (xs, vec![s])
        }
    };
    let mu = opts.mu;
    let above = d.iter().filter(|&&v| v > mu).count() as u64;
    let nonzero = d.iter().filter(|&&v| v != mu).count() as u64;
    if nonzero == 0 {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    let b = super::binom_test(
        above,
        nonzero,
        0.5,
        &TestOptions {
            alternative: opts.alternative,
            conf_level: opts.conf_level,
        },
    )?;
    let mut sorted = d.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let big_n = sorted.len();
    let bin = Binomial::new(0.5, big_n as u64).expect("valid binomial");
    // Largest k ≥ 1 with P(B ≤ k − 1) ≤ a; 0 if none.
    let order_k = |a: f64| {
        let mut k = 0;
        while k < big_n && bin.cdf(k as u64) <= a {
            k += 1;
        }
        k
    };
    let alpha = 1.0 - opts.conf_level;
    let ci = match opts.alternative {
        Alternative::TwoSided => match order_k(alpha / 2.0) {
            0 => (f64::NEG_INFINITY, f64::INFINITY),
            k => (sorted[k - 1], sorted[big_n - k]),
        },
        Alternative::Greater => match order_k(alpha) {
            0 => (f64::NEG_INFINITY, f64::INFINITY),
            k => (sorted[k - 1], f64::INFINITY),
        },
        Alternative::Less => match order_k(alpha) {
            0 => (f64::NEG_INFINITY, f64::INFINITY),
            k => (f64::NEG_INFINITY, sorted[big_n - k]),
        },
    };
    Ok(rank_test(
        "Exact sign test",
        above as f64,
        b.p_values,
        median(&sorted),
        ci,
        opts.conf_level,
        samples,
        opts,
    ))
}

/// Finite values of each group; needs 2 groups with a value each.
fn groups_finite(groups: &[&[f64]]) -> Result<(Vec<Vec<f64>>, Vec<SampleSummary>), StatsError> {
    if groups.len() < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "need at least 2 groups, got {}",
            groups.len()
        )));
    }
    let mut data = Vec::with_capacity(groups.len());
    let mut samples = Vec::with_capacity(groups.len());
    for g in groups {
        let x = finite(g);
        if x.is_empty() {
            return Err(StatsError::TooFewValues { needed: 1, got: 0 });
        }
        samples.push(summarize(&x, g.len() - x.len()));
        data.push(x);
    }
    Ok((data, samples))
}

fn omnibus(
    method: &'static str,
    statistic: f64,
    df: f64,
    samples: Vec<SampleSummary>,
) -> HypothesisTest {
    let nan = f64::NAN;
    let p = ChiSquared::new(df)
        .expect("positive degrees of freedom")
        .sf(statistic);
    let p_values = PValues {
        two_sided: p,
        less: nan,
        greater: nan,
    };
    HypothesisTest {
        method,
        statistic,
        df: vec![df],
        p_values,
        alternative: Alternative::TwoSided,
        p_value: p,
        null_value: nan,
        estimate: nan,
        conf_level: 0.95,
        conf_int: None,
        effect_size: None,
        samples,
        counts: Vec::new(),
    }
}

/// Mean ranks per group in the pooled sample, the tie groups and the total count.
fn pooled_ranks(data: &[Vec<f64>]) -> (Vec<f64>, Vec<usize>, usize) {
    let pooled: Vec<f64> = data.iter().flatten().copied().collect();
    let (r, ties) = ranks(&pooled);
    let mut mean_ranks = Vec::with_capacity(data.len());
    let mut start = 0;
    for g in data {
        let s: f64 = r[start..start + g.len()].iter().sum();
        mean_ranks.push(s / g.len() as f64);
        start += g.len();
    }
    (mean_ranks, ties, pooled.len())
}

/// Kruskal–Wallis rank sum test of k groups, like R `kruskal.test`:
/// `H = (12/(N(N+1)) Σ Rᵢ²/nᵢ − 3(N+1)) / (1 − Σ(t³ − t)/(N³ − N))` against χ² with
/// `k − 1` degrees of freedom. Needs 2 groups with a value each and not all values equal.
pub fn kruskal_wallis(groups: &[&[f64]]) -> Result<HypothesisTest, StatsError> {
    let (data, samples) = groups_finite(groups)?;
    let (mean_ranks, ties, n) = pooled_ranks(&data);
    let nf = n as f64;
    let denom = 1.0 - tie_sum(&ties) / (nf * nf * nf - nf);
    if denom <= 0.0 {
        return Err(StatsError::ConstantData);
    }
    let s: f64 = mean_ranks
        .iter()
        .zip(&data)
        .map(|(r, g)| r * r * g.len() as f64)
        .sum();
    let h = (12.0 * s / (nf * (nf + 1.0)) - 3.0 * (nf + 1.0)) / denom;
    Ok(omnibus(
        "Kruskal-Wallis rank sum test",
        h,
        (data.len() - 1) as f64,
        samples,
    ))
}

/// Multiple-testing adjustment of p-values (R `p.adjust`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PAdjust {
    /// No adjustment.
    None,
    /// Bonferroni: `min(1, m p)`.
    Bonferroni,
    /// Holm's step-down method (controls the family-wise error rate; R's default).
    #[default]
    Holm,
    /// Benjamini–Hochberg step-up method (controls the false discovery rate; `"BH"`).
    BenjaminiHochberg,
}

/// Adjusted p-values, like R `p.adjust(p, method)`, in the order of `p`.
pub fn p_adjust(p: &[f64], method: PAdjust) -> Vec<f64> {
    let m = p.len() as f64;
    let mut out = p.to_vec();
    match method {
        PAdjust::None => {}
        PAdjust::Bonferroni => out.iter_mut().for_each(|v| *v = (m * *v).min(1.0)),
        PAdjust::Holm => p_adjust_holm(&mut out),
        PAdjust::BenjaminiHochberg => {
            // pmin(1, cummin(m/i p_(i))) from the largest p down.
            let mut order: Vec<usize> = (0..p.len()).collect();
            order.sort_by(|&a, &b| p[b].total_cmp(&p[a]));
            let mut running = f64::INFINITY;
            for (k, &idx) in order.iter().enumerate() {
                let i = m - k as f64;
                running = running.min(m / i * p[idx]);
                out[idx] = running.min(1.0);
            }
        }
    }
    out
}

/// One pair of [`dunn_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct DunnComparison {
    /// Index of the later group of the pair.
    pub group: usize,
    /// Index of the earlier group it is compared with.
    pub versus: usize,
    /// `mean rank(group) − mean rank(versus)`.
    pub diff: f64,
    /// `z = diff / se`.
    pub z: f64,
    /// Unadjusted two-sided p-value.
    pub p_unadjusted: f64,
    /// Adjusted p-value.
    pub p_value: f64,
}

/// Result of [`dunn_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct Dunn {
    /// The adjustment of [`DunnComparison::p_value`].
    pub adjust: PAdjust,
    /// Mean rank of each group in the pooled sample.
    pub mean_ranks: Vec<f64>,
    /// All `k(k − 1)/2` pairs: for groups `0 < 1 < 2` the order is `1-0, 2-0, 2-1`.
    pub comparisons: Vec<DunnComparison>,
}

/// Dunn's post-hoc test after [`kruskal_wallis`], like `FSA::dunnTest` (two-sided):
/// `z = (R̄ⱼ − R̄ᵢ) / √((N(N+1)/12 − Σ(t³ − t)/(12(N − 1))) (1/nᵢ + 1/nⱼ))` with mean
/// ranks `R̄` in the pooled sample, p-values adjusted with `adjust`. (`dunn.test` reports
/// the one-sided `P(Z ≥ |z|)`, half of these unadjusted p-values.)
pub fn dunn_test(groups: &[&[f64]], adjust: PAdjust) -> Result<Dunn, StatsError> {
    let (data, _) = groups_finite(groups)?;
    let (mean_ranks, ties, n) = pooled_ranks(&data);
    let nf = n as f64;
    let var = nf * (nf + 1.0) / 12.0 - tie_sum(&ties) / (12.0 * (nf - 1.0));
    if var.is_nan() || var <= 0.0 {
        return Err(StatsError::ConstantData);
    }
    let nd = std_normal();
    let mut comparisons = Vec::new();
    for i in 0..data.len() {
        for j in i + 1..data.len() {
            let diff = mean_ranks[j] - mean_ranks[i];
            let se = (var * (1.0 / data[i].len() as f64 + 1.0 / data[j].len() as f64)).sqrt();
            let z = diff / se;
            let p = (2.0 * nd.sf(z.abs())).min(1.0);
            comparisons.push(DunnComparison {
                group: j,
                versus: i,
                diff,
                z,
                p_unadjusted: p,
                p_value: p,
            });
        }
    }
    let raw: Vec<f64> = comparisons.iter().map(|c| c.p_unadjusted).collect();
    for (c, p) in comparisons.iter_mut().zip(p_adjust(&raw, adjust)) {
        c.p_value = p;
    }
    Ok(Dunn {
        adjust,
        mean_ranks,
        comparisons,
    })
}

/// Friedman rank sum test, like R `friedman.test(y)` for a matrix `y` whose rows are the
/// `blocks` and whose columns are the k treatments: within-block midranks,
/// `Q = 12 Σ (Rⱼ − n(k+1)/2)² / (n k (k+1) − Σ(t³ − t)/(k − 1))` against χ² with `k − 1`
/// degrees of freedom. Blocks with a NaN or ±∞ are dropped (R's complete cases). Needs 2
/// treatments, one block and not all values tied within every block.
pub fn friedman(blocks: &[&[f64]]) -> Result<HypothesisTest, StatsError> {
    let k = blocks.first().map_or(0, |b| b.len());
    if k < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "need at least 2 treatments, got {k}"
        )));
    }
    if let Some(b) = blocks.iter().find(|b| b.len() != k) {
        return Err(StatsError::LengthMismatch { a: k, b: b.len() });
    }
    let complete: Vec<&[f64]> = blocks
        .iter()
        .copied()
        .filter(|b| b.iter().all(|v| v.is_finite()))
        .collect();
    let n = complete.len();
    if n == 0 {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    let mut col_sums = vec![0.0; k];
    let mut ties_total = 0.0;
    for b in &complete {
        let (r, ties) = ranks(b);
        col_sums.iter_mut().zip(&r).for_each(|(s, r)| *s += r);
        ties_total += tie_sum(&ties);
    }
    let (nf, kf) = (n as f64, k as f64);
    let denom = nf * kf * (kf + 1.0) - ties_total / (kf - 1.0);
    if denom <= 0.0 {
        return Err(StatsError::ConstantData);
    }
    let ss: f64 = col_sums
        .iter()
        .map(|s| (s - nf * (kf + 1.0) / 2.0).powi(2))
        .sum();
    let samples = (0..k)
        .map(|j| {
            let col: Vec<f64> = complete.iter().map(|b| b[j]).collect();
            summarize(&col, blocks.len() - n)
        })
        .collect();
    Ok(omnibus(
        "Friedman rank sum test",
        12.0 * ss / denom,
        kf - 1.0,
        samples,
    ))
}

/// `P(statistic < s)` of the two-sample Kolmogorov–Smirnov statistic without ties: the
/// share of the `C(m + n, m)` lattice paths along which `ok(i n − j m)` holds at every
/// point (`i` values of `x` and `j` of `y` seen).
fn smirnov_paths(m: usize, n: usize, ok: impl Fn(i64) -> bool) -> f64 {
    let (mi, ni) = (m as i64, n as i64);
    // u[j]: number of paths to (i, j) that stayed inside (fits f64 for m·n < 10⁴ and far
    // beyond: C(200, 100) ≈ 9·10⁵⁸).
    let mut u = vec![0.0; n + 1];
    u[0] = if ok(0) { 1.0 } else { 0.0 };
    for j in 1..=n {
        u[j] = if ok(-(j as i64) * mi) { u[j - 1] } else { 0.0 };
    }
    for i in 1..=m {
        let ii = i as i64;
        if !ok(ii * ni) {
            u[0] = 0.0;
        }
        for j in 1..=n {
            u[j] = if ok(ii * ni - j as i64 * mi) {
                u[j] + u[j - 1]
            } else {
                0.0
            };
        }
    }
    let total: f64 = (1..=m).fold(1.0, |c, i| c * (n + i) as f64 / i as f64);
    u[n] / total
}

/// Two-sample Kolmogorov–Smirnov test, like R `ks.test(x, y)`.
///
/// The statistic is `D = sup |Fₓ − F_y|` (two-sided), `D⁺ = sup (Fₓ − F_y)` (`Greater`:
/// the CDF of `x` lies above that of `y`) or `D⁻ = sup (F_y − Fₓ)` (`Less`); the reported
/// statistic is the one of [`RankTestOptions::alternative`] and each p-value uses its own.
/// Exact p-values (enumerated lattice paths) are used when `m·n < 10000` and there are no
/// ties (unless [`RankTestOptions::exact`] is `Some(false)`); otherwise the asymptotic
/// Kolmogorov distribution of `√(mn/(m+n)) D` and `exp(−2 mn/(m+n) D±²)` for the one-sided
/// tests. Needs a value per sample.
pub fn ks_test_two(
    x: &[f64],
    y: &[f64],
    opts: &RankTestOptions,
) -> Result<HypothesisTest, StatsError> {
    let (xs, ys) = (finite(x), finite(y));
    for s in [&xs, &ys] {
        if s.is_empty() {
            return Err(StatsError::TooFewValues { needed: 1, got: 0 });
        }
    }
    let samples = vec![
        summarize(&xs, x.len() - xs.len()),
        summarize(&ys, y.len() - ys.len()),
    ];
    let (m, n) = (xs.len(), ys.len());
    // Walk the pooled sample; evaluate i n − j m only after the last of tied values.
    let mut pooled: Vec<(f64, bool)> = xs
        .iter()
        .map(|&v| (v, true))
        .chain(ys.iter().map(|&v| (v, false)))
        .collect();
    pooled.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ties = pooled.windows(2).any(|w| w[0].0 == w[1].0);
    let (mut i, mut j) = (0i64, 0i64);
    let (mut up, mut down) = (0i64, 0i64);
    for (k, &(v, is_x)) in pooled.iter().enumerate() {
        if is_x {
            i += 1;
        } else {
            j += 1;
        }
        if k + 1 < pooled.len() && pooled[k + 1].0 == v {
            continue;
        }
        let s = i * n as i64 - j * m as i64;
        up = up.max(s);
        down = down.max(-s);
    }
    let mn = (m * n) as f64;
    let (d_plus, d_minus) = (up as f64 / mn, down as f64 / mn);
    let d = d_plus.max(d_minus);
    let exact = !ties && opts.exact.unwrap_or(m * n < 10000);
    let p_values = if exact {
        let two = up.max(down);
        PValues {
            two_sided: (1.0 - smirnov_paths(m, n, |s| s.abs() < two)).clamp(0.0, 1.0),
            less: (1.0 - smirnov_paths(m, n, |s| -s < down)).clamp(0.0, 1.0),
            greater: (1.0 - smirnov_paths(m, n, |s| s < up)).clamp(0.0, 1.0),
        }
    } else {
        let scale = mn / (m + n) as f64;
        PValues {
            two_sided: kolmogorov_limit_sf(scale.sqrt() * d),
            less: (-2.0 * scale * d_minus * d_minus).exp(),
            greater: (-2.0 * scale * d_plus * d_plus).exp(),
        }
    };
    let statistic = match opts.alternative {
        Alternative::TwoSided => d,
        Alternative::Greater => d_plus,
        Alternative::Less => d_minus,
    };
    let nan = f64::NAN;
    Ok(HypothesisTest {
        method: if exact {
            "Exact two-sample Kolmogorov-Smirnov test"
        } else {
            "Asymptotic two-sample Kolmogorov-Smirnov test"
        },
        statistic,
        df: Vec::new(),
        p_values,
        alternative: opts.alternative,
        p_value: p_values.get(opts.alternative),
        null_value: nan,
        estimate: nan,
        conf_level: opts.conf_level,
        conf_int: None,
        effect_size: None,
        samples,
        counts: Vec::new(),
    })
}

/// Mood's median test of k groups, like `scipy.stats.median_test(*groups)` (defaults
/// `ties = "below"`, `correction = True`): the Pearson χ² test of the 2 × k table of the
/// counts above and not above the grand median, with Yates' correction for two groups.
/// [`HypothesisTest::estimate`] is the grand median. Needs 2 groups with a value each and
/// values on both sides of the grand median.
pub fn median_test(groups: &[&[f64]]) -> Result<HypothesisTest, StatsError> {
    let (data, samples) = groups_finite(groups)?;
    let pooled: Vec<f64> = data.iter().flatten().copied().collect();
    let grand = median(&pooled);
    let above: Vec<f64> = data
        .iter()
        .map(|g| g.iter().filter(|&&v| v > grand).count() as f64)
        .collect();
    let below: Vec<f64> = data
        .iter()
        .zip(&above)
        .map(|(g, a)| g.len() as f64 - a)
        .collect();
    if above.iter().all(|&a| a == 0.0) || below.iter().all(|&b| b == 0.0) {
        return Err(StatsError::ConstantData);
    }
    let table = chi2_contingency(&[above, below], true, 0.05)?;
    let mut r = omnibus(
        "Mood's median test",
        table.test.statistic,
        table.df,
        samples,
    );
    r.estimate = grand;
    Ok(r)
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

    fn opts(alternative: Alternative) -> RankTestOptions {
        RankTestOptions::alternative(alternative)
    }

    // R ?wilcox.test: Hollander & Wolfe (1973), p. 29f., depression scale.
    const DEPR_X: [f64; 9] = [1.83, 0.50, 1.62, 2.48, 1.68, 1.88, 1.55, 3.06, 1.30];
    #[allow(clippy::approx_constant)] // 3.14 is data, not π.
    const DEPR_Y: [f64; 9] = [0.878, 0.647, 0.598, 2.05, 1.06, 1.29, 1.06, 3.14, 1.29];
    // R ?wilcox.test: Hollander & Wolfe (1973), p. 69f., permeability constants.
    const PERM_X: [f64; 10] = [0.80, 0.83, 1.89, 1.04, 1.45, 1.38, 1.91, 1.64, 0.73, 1.46];
    const PERM_Y: [f64; 5] = [1.15, 0.88, 0.90, 0.74, 1.21];

    #[test]
    fn exact_distributions_small_n() {
        // By hand: subsets of {1, 2, 3} by sum 0..6: {}, {1}, {2}, {3},{1,2}, {1,3}, {2,3},
        // {1,2,3}.
        assert_eq!(signrank_counts(3), vec![1.0, 1.0, 1.0, 2.0, 1.0, 1.0, 1.0]);
        // n = 4: 16 subsets, sums 0..10.
        assert_eq!(
            signrank_counts(4),
            vec![1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0]
        );
        // By hand: m = n = 2, the 6 orderings xxyy, xyxy, xyyx, yxxy, yxyx, yyxx give
        // U = 0, 1, 2, 2, 3, 4.
        assert_eq!(wilcox_counts(2, 2), vec![1.0, 1.0, 2.0, 1.0, 1.0]);
        // m = 1, n = 3: U = 0..3 once each; m = 3, n = 1 the same by symmetry.
        assert_eq!(wilcox_counts(1, 3), vec![1.0; 4]);
        assert_eq!(wilcox_counts(3, 1), vec![1.0; 4]);
        // m = 2, n = 3: 10 orderings, U = 0..6 with counts 1,1,2,2,2,1,1 (by hand).
        assert_eq!(wilcox_counts(2, 3), vec![1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0]);
        // R qsignrank(0.025, 9) = 6 (P(V ≤ 5) = 10/512 < 0.025 ≤ P(V ≤ 6) = 14/512, by
        // hand from the subset counts).
        assert_eq!(quantile_counts(&signrank_counts(9), 0.025), 6);
    }

    #[test]
    fn signed_rank_depression_paired() {
        // R: wilcox.test(x, y, paired = TRUE, alternative = "greater")
        //   V = 40, p-value = 0.01953
        // By hand: the negative differences have ranks 2 and 3, V = 45 − 5; P(V ≥ 40) =
        // P(V ≤ 5) = 10/512.
        let r = wilcoxon_signed_rank(&DEPR_X, Some(&DEPR_Y), &opts(Alternative::Greater)).unwrap();
        assert_eq!(r.statistic, 40.0);
        printed(r.p_value, "0.01953");
        assert_close(r.p_value, 10.0 / 512.0, 1e-12);
        assert_eq!(r.method, "Wilcoxon signed rank exact test");
        // Two-sided exact: 2 · 10/512.
        let r = wilcoxon_signed_rank(&DEPR_X, Some(&DEPR_Y), &opts(Alternative::TwoSided)).unwrap();
        assert_close(r.p_value, 20.0 / 512.0, 1e-12);
        // Normal approximation by formula: z = (40 − 22.5 − 0.5)/√(9·10·19/24).
        let o = RankTestOptions {
            exact: Some(false),
            ..opts(Alternative::Greater)
        };
        let r = wilcoxon_signed_rank(&DEPR_X, Some(&DEPR_Y), &o).unwrap();
        let z = 17.0 / (9.0f64 * 10.0 * 19.0 / 24.0).sqrt();
        assert_close(r.p_value, std_normal().sf(z), 1e-12);
    }

    #[test]
    fn signed_rank_small_case_ci() {
        // n = 3, x = 1, 2, 4: Walsh averages 1, 1.5, 2, 2.5, 3, 4; V = 6, P(V ≥ 6) = 1/8.
        let r = wilcoxon_signed_rank(&[1.0, 2.0, 4.0], None, &opts(Alternative::Greater)).unwrap();
        assert_eq!(r.statistic, 6.0);
        assert_close(r.p_value, 0.125, 1e-12);
        assert_close(r.estimate, 2.25, 1e-12);
        // qsignrank(0.05, 3) = 0 → 1: lower limit = smallest Walsh average.
        assert_eq!(r.conf_int.unwrap(), (1.0, f64::INFINITY));
        // Two-sided: p = min(1, 2/8); interval from the extreme Walsh averages.
        let r = wilcoxon_signed_rank(&[1.0, 2.0, 4.0], None, &opts(Alternative::TwoSided)).unwrap();
        assert_close(r.p_value, 0.25, 1e-12);
        assert_eq!(r.conf_int.unwrap(), (1.0, 4.0));
        // A zero difference forces the normal approximation (R drops it).
        let r =
            wilcoxon_signed_rank(&[0.0, 1.0, 2.0, 4.0], None, &RankTestOptions::default()).unwrap();
        assert_eq!(
            r.method,
            "Wilcoxon signed rank test with continuity correction"
        );
        assert_eq!(r.statistic, 6.0);
        let z = (6.0 - 3.0 - 0.5) / (3.0f64 * 4.0 * 7.0 / 24.0).sqrt();
        assert_close(r.p_value, 2.0 * std_normal().sf(z), 1e-12);
        let ci = r.conf_int.unwrap();
        assert!(ci.0 <= r.estimate && r.estimate <= ci.1);
    }

    #[test]
    fn rank_sum_permeability() {
        // R: wilcox.test(x, y, alternative = "g")  # greater
        //   W = 35, p-value = 0.1272
        let r = mann_whitney(&PERM_X, &PERM_Y, &opts(Alternative::Greater)).unwrap();
        assert_eq!(r.statistic, 35.0);
        printed(r.p_value, "0.1272");
        assert_eq!(r.method, "Wilcoxon rank sum exact test");
        // R: wilcox.test(x, y, alternative = "greater", exact = FALSE, correct = FALSE)
        //   W = 35, p-value = 0.1103
        let o = RankTestOptions {
            exact: Some(false),
            correct: false,
            ..opts(Alternative::Greater)
        };
        let r = mann_whitney(&PERM_X, &PERM_Y, &o).unwrap();
        printed(r.p_value, "0.1103");
        assert_eq!(r.method, "Wilcoxon rank sum test");
        let ci = r.conf_int.unwrap();
        assert!(ci.0 <= r.estimate && ci.1 == f64::INFINITY);
    }

    #[test]
    fn rank_sum_small_case_ci() {
        // m = n = 2, x below y: U = 0, P(U ≤ 0) = 1/6; differences x − y sorted:
        // -3, -2, -2, -1 → Hodges–Lehmann −2.
        let r = mann_whitney(&[1.0, 2.0], &[3.0, 4.0], &opts(Alternative::Less)).unwrap();
        assert_eq!(r.statistic, 0.0);
        assert_close(r.p_value, 1.0 / 6.0, 1e-12);
        assert_close(r.p_values.two_sided, 2.0 / 6.0, 1e-12);
        assert_close(r.p_values.greater, 1.0, 1e-12);
        assert_eq!(r.estimate, -2.0);
        // qwilcox(0.05, 2, 2) = 0 → 1, ql = 3: upper limit = largest difference.
        assert_eq!(r.conf_int.unwrap(), (f64::NEG_INFINITY, -1.0));
        // Ties force the normal approximation with tie correction.
        let r = mann_whitney(&[1.0, 2.0, 2.0], &[2.0, 3.0], &RankTestOptions::default()).unwrap();
        assert_eq!(
            r.method,
            "Wilcoxon rank sum test with continuity correction"
        );
        // Ranks 1, 3, 3 | 3, 5: W = 7 − 6 = 1; σ² = 6/12 (6 − 24/20).
        assert_eq!(r.statistic, 1.0);
        let z = (1.0 - 3.0 + 0.5) / (0.5f64 * (6.0 - 24.0 / 20.0)).sqrt();
        assert_close(r.p_value, 2.0 * std_normal().cdf(z), 1e-12);
    }

    #[test]
    fn sign_test_by_hand() {
        // Depression differences: 7 of 9 positive; binom.test(7, 9): P(X ≥ 7) = 46/512.
        let r = sign_test(&DEPR_X, Some(&DEPR_Y), &opts(Alternative::Greater)).unwrap();
        assert_eq!(r.statistic, 7.0);
        assert_close(r.p_value, 46.0 / 512.0, 1e-12);
        // Two-sided interval: P(B ≤ 1) = 10/512 ≤ 0.025 < P(B ≤ 2): k = 2,
        // [d₍₂₎, d₍₈₎] of the sorted differences (−0.147, −0.08, 0.01, …, 0.952, 1.022).
        let r = sign_test(&DEPR_X, Some(&DEPR_Y), &RankTestOptions::default()).unwrap();
        let ci = r.conf_int.unwrap();
        assert_close(ci.0, -0.08, 1e-9);
        assert_close(ci.1, 0.952, 1e-9);
        assert_close(r.estimate, 0.49, 1e-9);
    }

    // R ?kruskal.test: Hollander & Wolfe (1973), 116, mucociliary efficiency.
    const KW_X: [f64; 5] = [2.9, 3.0, 2.5, 2.6, 3.2];
    const KW_Y: [f64; 4] = [3.8, 2.7, 4.0, 2.4];
    const KW_Z: [f64; 5] = [2.8, 3.4, 3.7, 2.2, 2.0];

    #[test]
    fn kruskal_wallis_hollander_wolfe() {
        // R: kruskal.test(list(x, y, z))
        //   Kruskal-Wallis chi-squared = 0.77143, df = 2, p-value = 0.68
        let r = kruskal_wallis(&[&KW_X, &KW_Y, &KW_Z]).unwrap();
        printed(r.statistic, "0.77143");
        assert_eq!(r.df, vec![2.0]);
        printed(r.p_value, "0.68");
        // By hand: rank sums 36, 36, 33: H = 12·801/210 − 45 = 0.771428…; p = e^(−H/2).
        assert_close(r.statistic, 12.0 * 801.0 / 210.0 - 45.0, 1e-12);
        assert_close(r.p_value, (-r.statistic / 2.0).exp(), 1e-12);
    }

    #[test]
    fn dunn_by_hand_and_p_adjust() {
        // Mean ranks 7.2, 9, 6.6 (rank sums above); N = 14, no ties: var = 14·15/12.
        let d = dunn_test(&[&KW_X, &KW_Y, &KW_Z], PAdjust::Bonferroni).unwrap();
        assert_close(d.mean_ranks[1], 9.0, 1e-12);
        let c = &d.comparisons[0];
        assert_eq!((c.group, c.versus), (1, 0));
        let z = 1.8 / (17.5f64 * (1.0 / 5.0 + 1.0 / 4.0)).sqrt();
        assert_close(c.z, z, 1e-12);
        assert_close(c.p_unadjusted, 2.0 * std_normal().sf(z), 1e-12);
        assert_close(c.p_value, (3.0 * c.p_unadjusted).min(1.0), 1e-12);
        // R: p.adjust(c(0.01, 0.02, 0.03, 0.04, 0.05), "BH") = 0.05 for all five;
        // "holm": 0.05 0.08 0.09 0.09 0.09 (by hand: 5·0.01, 4·0.02, max(0.08, 3·0.03), …).
        let p = [0.01, 0.02, 0.03, 0.04, 0.05];
        for v in p_adjust(&p, PAdjust::BenjaminiHochberg) {
            assert_close(v, 0.05, 1e-12);
        }
        let holm = p_adjust(&p, PAdjust::Holm);
        for (g, w) in holm.iter().zip([0.05, 0.08, 0.09, 0.09, 0.09]) {
            assert_close(*g, w, 1e-12);
        }
        // BH by hand, unsorted input: p = 0.04, 0.001, 0.03 (m = 3): sorted 0.001·3,
        // min(0.03·3/2, 0.04) = 0.04, 0.04.
        let bh = p_adjust(&[0.04, 0.001, 0.03], PAdjust::BenjaminiHochberg);
        assert_close(bh[0], 0.04, 1e-12);
        assert_close(bh[1], 0.003, 1e-12);
        assert_close(bh[2], 0.04, 1e-12);
    }

    #[test]
    fn friedman_rounding_times() {
        // R ?friedman.test: Hollander & Wolfe (1973), p. 140ff., rounding first base.
        let rt: [[f64; 3]; 22] = [
            [5.40, 5.50, 5.55],
            [5.85, 5.70, 5.75],
            [5.20, 5.60, 5.50],
            [5.55, 5.50, 5.40],
            [5.90, 5.85, 5.70],
            [5.45, 5.55, 5.60],
            [5.40, 5.40, 5.35],
            [5.45, 5.50, 5.35],
            [5.25, 5.15, 5.00],
            [5.85, 5.80, 5.70],
            [5.25, 5.20, 5.10],
            [5.65, 5.55, 5.45],
            [5.60, 5.35, 5.45],
            [5.05, 5.00, 4.95],
            [5.50, 5.50, 5.40],
            [5.45, 5.55, 5.50],
            [5.55, 5.55, 5.35],
            [5.45, 5.50, 5.55],
            [5.50, 5.45, 5.25],
            [5.65, 5.60, 5.40],
            [5.70, 5.65, 5.55],
            [6.30, 6.30, 6.25],
        ];
        let blocks: Vec<&[f64]> = rt.iter().map(|r| r.as_slice()).collect();
        // R: friedman.test(RoundingTimes)
        //   Friedman chi-squared = 11.143, df = 2, p-value = 0.003805
        let r = friedman(&blocks).unwrap();
        printed(r.statistic, "11.143");
        printed(r.p_value, "0.003805");
        // By hand, 2 blocks × 2 treatments, no ties: Q = 12·(1 + 1)/(2·2·3) = 2.
        let r = friedman(&[&[1.0, 2.0], &[3.0, 4.0]]).unwrap();
        assert_close(r.statistic, 2.0, 1e-12);
    }

    #[test]
    fn ks_two_sample_exact_small() {
        // By hand: m = n = 2, x below y: D = 1 only for xxyy and yyxx → p = 2/6;
        // D⁺ = sup(Fₓ − F_y) = 1 only for xxyy → 1/6; D⁻ = 0 → p = 1.
        let r = ks_test_two(&[1.0, 2.0], &[3.0, 4.0], &RankTestOptions::default()).unwrap();
        assert_eq!(r.statistic, 1.0);
        assert_close(r.p_value, 1.0 / 3.0, 1e-12);
        assert_close(r.p_values.greater, 1.0 / 6.0, 1e-12);
        assert_close(r.p_values.less, 1.0, 1e-12);
        // m = n = 3 separated: 2 of C(6, 3) = 20 orderings → 0.1.
        let r = ks_test_two(
            &[1.0, 2.0, 3.0],
            &[4.0, 5.0, 6.0],
            &RankTestOptions::default(),
        )
        .unwrap();
        assert_close(r.p_value, 0.1, 1e-12);
        // m = n = 2, xyxy: D = 1/2 is attained by every ordering → p = 1.
        let r = ks_test_two(&[1.0, 3.0], &[2.0, 4.0], &RankTestOptions::default()).unwrap();
        assert_close(r.statistic, 0.5, 1e-12);
        assert_close(r.p_value, 1.0, 1e-12);
        // Asymptotic two-sided: Kolmogorov limit at √(mn/(m+n)) D.
        let o = RankTestOptions {
            exact: Some(false),
            ..RankTestOptions::default()
        };
        let r = ks_test_two(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0], &o).unwrap();
        assert_close(r.p_value, kolmogorov_limit_sf(1.5f64.sqrt()), 1e-12);
        assert_close(r.p_values.greater, (-3.0f64).exp(), 1e-12);
    }

    #[test]
    fn mood_median_scipy_example() {
        // scipy.stats.median_test docs example: grand median 34, table
        // [[5, 10, 7], [11, 5, 10]], p ≈ 0.1261 (χ² ≈ 4.142 by hand from the table).
        let g1 = [
            10.0, 14.0, 14.0, 18.0, 20.0, 22.0, 24.0, 25.0, 31.0, 31.0, 32.0, 39.0, 43.0, 43.0,
            48.0, 49.0,
        ];
        let g2 = [
            28.0, 30.0, 31.0, 33.0, 34.0, 35.0, 36.0, 40.0, 44.0, 55.0, 57.0, 61.0, 91.0, 92.0,
            99.0,
        ];
        let g3 = [
            0.0, 3.0, 9.0, 22.0, 23.0, 25.0, 25.0, 33.0, 34.0, 34.0, 40.0, 45.0, 46.0, 48.0, 62.0,
            67.0, 84.0,
        ];
        let r = median_test(&[&g1, &g2, &g3]).unwrap();
        assert_eq!(r.estimate, 34.0);
        printed(r.statistic, "4.142");
        printed(r.p_value, "0.1261");
    }
}
