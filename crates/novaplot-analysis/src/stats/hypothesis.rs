//! Parametric hypothesis tests (STA-03): t-tests, z-tests, tests on variances, proportions
//! and Poisson rates, following the conventions (and names) of R's `stats` package.
//!
//! Every test returns a [`HypothesisTest`] with the statistic, its degrees of freedom, the
//! p-values of all three alternatives, the confidence interval for the chosen
//! [`TestOptions::alternative`], an effect size where one is standard, and summaries of the
//! samples. NaN and ±∞ are dropped per sample (per pair for the paired t-test); too few
//! values or zero spread give a [`StatsError`].
//!
//! | Function | R |
//! |---|---|
//! | [`t_test_one`], [`t_test_two`], [`t_test_paired`] | `t.test` |
//! | [`z_test_one`], [`z_test_two`] | `BSDA::z.test` |
//! | [`var_test`] | `var.test` |
//! | [`chisq_var_test`] | `EnvStats::varTest` |
//! | [`levene_test`] | `car::leveneTest` |
//! | [`bartlett_test`] | `bartlett.test` |
//! | [`binom_test`] | `binom.test` |
//! | [`prop_test_one`], [`prop_test_two`] | `prop.test` |
//! | [`poisson_test_one`], [`poisson_test_two`] | `poisson.test` |

use statrs::distribution::{
    Beta, Binomial, ChiSquared, ContinuousCDF, Discrete, DiscreteCDF, FisherSnedecor, Gamma,
    Normal, Poisson,
};

use super::{Alternative, StatsError, TestResult, central_moments, check_alpha, sorted_finite};
use crate::fit::{student_t_quantile, student_t_sf};

/// Alternative hypothesis and confidence level of a test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestOptions {
    /// Which alternative [`HypothesisTest::p_value`] and the confidence interval refer to
    /// (`Less`: the parameter is below the null value). Default two-sided.
    pub alternative: Alternative,
    /// Confidence level of the interval, in (0, 1). Default 0.95.
    pub conf_level: f64,
}

impl Default for TestOptions {
    fn default() -> Self {
        Self {
            alternative: Alternative::TwoSided,
            conf_level: 0.95,
        }
    }
}

impl TestOptions {
    /// Options with the given alternative and the default 95 % confidence level.
    pub fn alternative(alternative: Alternative) -> Self {
        Self {
            alternative,
            ..Self::default()
        }
    }
}

/// p-values of a test for all three alternatives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PValues {
    /// Two-sided p-value (for the k-sample tests [`levene_test`] and [`bartlett_test`] the
    /// upper-tail p-value of the omnibus statistic).
    pub two_sided: f64,
    /// p-value for "parameter < null value" (NaN for the k-sample tests).
    pub less: f64,
    /// p-value for "parameter > null value" (NaN for the k-sample tests).
    pub greater: f64,
}

impl PValues {
    /// One-sided tails and twice the smaller one (at most 1) as the two-sided p-value.
    fn from_tails(less: f64, greater: f64) -> Self {
        Self {
            two_sided: (2.0 * less.min(greater)).min(1.0),
            less,
            greater,
        }
    }

    /// The p-value of `alternative`.
    pub fn get(&self, alternative: Alternative) -> f64 {
        match alternative {
            Alternative::TwoSided => self.two_sided,
            Alternative::Less => self.less,
            Alternative::Greater => self.greater,
        }
    }
}

/// Summary of one data sample of a test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleSummary {
    /// Number of finite values used.
    pub n: usize,
    /// Number of dropped values (NaN, ±∞; for the paired t-test incomplete pairs).
    pub missing: usize,
    /// Sample mean.
    pub mean: f64,
    /// Sample standard deviation (`n − 1` denominator; NaN for one value).
    pub sd: f64,
}

/// Summary of one count of a proportion or Poisson test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CountSummary {
    /// Successes (proportion tests) or events (Poisson tests).
    pub count: u64,
    /// Trials (proportion tests) or time base (Poisson tests).
    pub size: f64,
    /// `count / size`: the observed proportion or rate.
    pub estimate: f64,
}

/// Result of a hypothesis test in this module (R's `htest`).
#[derive(Clone, Debug, PartialEq)]
pub struct HypothesisTest {
    /// Name of the test as R prints it, e.g. "Welch Two Sample t-test".
    pub method: &'static str,
    /// The test statistic: t, z, F, χ² (X-squared, K-squared), or the count for the exact
    /// binomial and Poisson tests.
    pub statistic: f64,
    /// Degrees of freedom of the statistic: none (z and exact tests), one (t, χ²) or two
    /// (numerator and denominator of F).
    pub df: Vec<f64>,
    /// p-values of all three alternatives.
    pub p_values: PValues,
    /// The alternative of [`HypothesisTest::p_value`] and [`HypothesisTest::conf_int`].
    pub alternative: Alternative,
    /// p-value of [`HypothesisTest::alternative`].
    pub p_value: f64,
    /// Parameter value under the null hypothesis (mean, difference, variance ratio,
    /// variance, proportion, rate or rate ratio; NaN for the k-sample tests).
    pub null_value: f64,
    /// Estimate of that parameter (NaN for the k-sample tests).
    pub estimate: f64,
    /// Confidence level of [`HypothesisTest::conf_int`].
    pub conf_level: f64,
    /// Confidence interval of the parameter for [`HypothesisTest::alternative`]; one-sided
    /// intervals are open to ±∞ (or to the end of the parameter range). `None` for the
    /// k-sample tests.
    pub conf_int: Option<(f64, f64)>,
    /// Cohen's d for the t-tests: `(estimate − null) / s`, with the SD of the sample, the
    /// pooled SD (two samples, also for Welch) or the SD of the differences (paired, d_z).
    pub effect_size: Option<f64>,
    /// Summaries of the data samples (empty for count tests).
    pub samples: Vec<SampleSummary>,
    /// Summaries of the counts (empty for data tests).
    pub counts: Vec<CountSummary>,
}

impl HypothesisTest {
    /// The statistic and p-value with the decision at significance level `alpha`.
    pub fn decision(&self, alpha: f64) -> TestResult {
        TestResult::new(self.statistic, self.p_value, alpha)
    }
}

fn check_conf(opts: &TestOptions) -> Result<(), StatsError> {
    check_alpha(opts.conf_level).map_err(|_| {
        StatsError::InvalidParameter(format!(
            "confidence level must be in (0, 1), got {}",
            opts.conf_level
        ))
    })
}

fn std_normal() -> Normal {
    Normal::new(0.0, 1.0).expect("valid standard normal")
}

fn summary_of(x: &[f64], missing: usize) -> SampleSummary {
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

/// Finite values of `data` and their summary; fails with fewer than `needed` values.
fn sample(data: &[f64], needed: usize) -> Result<(Vec<f64>, SampleSummary), StatsError> {
    let x: Vec<f64> = data.iter().copied().filter(|v| v.is_finite()).collect();
    if x.len() < needed {
        return Err(StatsError::TooFewValues {
            needed,
            got: x.len(),
        });
    }
    let s = summary_of(&x, data.len() - x.len());
    Ok((x, s))
}

/// Interval for a location `est` with standard error `se`; `q` is the quantile function
/// of the (symmetric) reference distribution.
fn location_ci(est: f64, se: f64, opts: &TestOptions, q: impl Fn(f64) -> f64) -> (f64, f64) {
    let c = opts.conf_level;
    match opts.alternative {
        Alternative::TwoSided => {
            let h = q(0.5 + c / 2.0) * se;
            (est - h, est + h)
        }
        Alternative::Less => (f64::NEG_INFINITY, est + q(c) * se),
        Alternative::Greater => (est - q(c) * se, f64::INFINITY),
    }
}

/// Fields shared by all constructors of [`HypothesisTest`].
struct Parts {
    method: &'static str,
    statistic: f64,
    df: Vec<f64>,
    p_values: PValues,
    null_value: f64,
    estimate: f64,
    conf_int: Option<(f64, f64)>,
    effect_size: Option<f64>,
    samples: Vec<SampleSummary>,
    counts: Vec<CountSummary>,
}

fn finish(p: Parts, opts: &TestOptions) -> HypothesisTest {
    HypothesisTest {
        method: p.method,
        statistic: p.statistic,
        df: p.df,
        p_values: p.p_values,
        alternative: opts.alternative,
        p_value: p.p_values.get(opts.alternative),
        null_value: p.null_value,
        estimate: p.estimate,
        conf_level: opts.conf_level,
        conf_int: p.conf_int,
        effect_size: p.effect_size,
        samples: p.samples,
        counts: p.counts,
    }
}

/// t-test result for estimate `est` with standard error `se` and `df` degrees of freedom.
#[allow(clippy::too_many_arguments)]
fn t_parts(
    method: &'static str,
    est: f64,
    se: f64,
    df: f64,
    mu: f64,
    sd_effect: f64,
    samples: Vec<SampleSummary>,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    if se.is_nan() || se <= 0.0 {
        return Err(StatsError::ConstantData);
    }
    let t = (est - mu) / se;
    let p_values = PValues::from_tails(student_t_sf(-t, df), student_t_sf(t, df));
    let conf_int = location_ci(est, se, opts, |p| student_t_quantile(p, df));
    Ok(finish(
        Parts {
            method,
            statistic: t,
            df: vec![df],
            p_values,
            null_value: mu,
            estimate: est,
            conf_int: Some(conf_int),
            effect_size: Some((est - mu) / sd_effect),
            samples,
            counts: Vec::new(),
        },
        opts,
    ))
}

/// One-sample t-test of the mean against `mu`, like R `t.test(x, mu = mu)`. Needs 2 values.
///
/// `t = (x̄ − μ) / (s/√n)` with `n − 1` degrees of freedom; the estimate is the mean and
/// the effect size Cohen's `d = (x̄ − μ)/s`.
pub fn t_test_one(x: &[f64], mu: f64, opts: &TestOptions) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    let (_, s) = sample(x, 2)?;
    let nf = s.n as f64;
    t_parts(
        "One Sample t-test",
        s.mean,
        s.sd / nf.sqrt(),
        nf - 1.0,
        mu,
        s.sd,
        vec![s],
        opts,
    )
}

/// Two-sample t-test of `mean(x) − mean(y)` against `mu`, like R
/// `t.test(x, y, mu = mu, var.equal = var_equal)`.
///
/// With `var_equal` the pooled variance and `nx + ny − 2` degrees of freedom (Student;
/// needs one value per sample and three in total), otherwise Welch's standard error and
/// Satterthwaite's degrees of freedom (needs two values per sample). The effect size is
/// Cohen's d with the pooled SD in both cases.
pub fn t_test_two(
    x: &[f64],
    y: &[f64],
    mu: f64,
    var_equal: bool,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    let per_sample = if var_equal { 1 } else { 2 };
    let (_, sx) = sample(x, per_sample)?;
    let (_, sy) = sample(y, per_sample)?;
    let (nx, ny) = (sx.n as f64, sy.n as f64);
    if sx.n + sy.n < 3 {
        return Err(StatsError::TooFewValues {
            needed: 3,
            got: sx.n + sy.n,
        });
    }
    // A single value contributes no squares (its SD is NaN).
    let ss = |s: &SampleSummary| {
        if s.n > 1 {
            s.sd * s.sd * (s.n as f64 - 1.0)
        } else {
            0.0
        }
    };
    let pooled = (ss(&sx) + ss(&sy)) / (nx + ny - 2.0);
    let (method, se, df) = if var_equal {
        (
            "Two Sample t-test",
            (pooled * (1.0 / nx + 1.0 / ny)).sqrt(),
            nx + ny - 2.0,
        )
    } else {
        let (vx, vy) = (sx.sd * sx.sd / nx, sy.sd * sy.sd / ny);
        let se2 = vx + vy;
        let df = se2 * se2 / (vx * vx / (nx - 1.0) + vy * vy / (ny - 1.0));
        ("Welch Two Sample t-test", se2.sqrt(), df)
    };
    t_parts(
        method,
        sx.mean - sy.mean,
        se,
        df,
        mu,
        pooled.sqrt(),
        vec![sx, sy],
        opts,
    )
}

/// Paired t-test of the mean difference `x − y` against `mu`, like R
/// `t.test(x, y, mu = mu, paired = TRUE)`. Pairs with a NaN or ±∞ are dropped; needs 2
/// complete pairs.
///
/// The effect size is `d_z = (mean(x − y) − μ) / sd(x − y)`. The samples summarise `x` and
/// `y` over the complete pairs.
pub fn t_test_paired(
    x: &[f64],
    y: &[f64],
    mu: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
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
    let d: Vec<f64> = xs.iter().zip(&ys).map(|(a, b)| a - b).collect();
    let (_, sd) = sample(&d, 2)?;
    let nf = sd.n as f64;
    t_parts(
        "Paired t-test",
        sd.mean,
        sd.sd / nf.sqrt(),
        nf - 1.0,
        mu,
        sd.sd,
        vec![summary_of(&xs, missing), summary_of(&ys, missing)],
        opts,
    )
}

/// z-test result for estimate `est` with known standard error `se`.
fn z_parts(
    method: &'static str,
    est: f64,
    se: f64,
    mu: f64,
    samples: Vec<SampleSummary>,
    opts: &TestOptions,
) -> HypothesisTest {
    let norm = std_normal();
    let z = (est - mu) / se;
    finish(
        Parts {
            method,
            statistic: z,
            df: Vec::new(),
            p_values: PValues::from_tails(norm.cdf(z), norm.sf(z)),
            null_value: mu,
            estimate: est,
            conf_int: Some(location_ci(est, se, opts, |p| norm.inverse_cdf(p))),
            effect_size: None,
            samples,
            counts: Vec::new(),
        },
        opts,
    )
}

fn check_sigma(sigma: f64) -> Result<(), StatsError> {
    if sigma > 0.0 && sigma.is_finite() {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "known standard deviation must be positive, got {sigma}"
        )))
    }
}

/// One-sample z-test of the mean against `mu` with known standard deviation `sigma`, like
/// `BSDA::z.test(x, mu = mu, sigma.x = sigma)`: `z = (x̄ − μ) / (σ/√n)`. Needs 1 value.
pub fn z_test_one(
    x: &[f64],
    sigma: f64,
    mu: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_sigma(sigma)?;
    let (_, s) = sample(x, 1)?;
    let se = sigma / (s.n as f64).sqrt();
    Ok(z_parts("One-sample z-Test", s.mean, se, mu, vec![s], opts))
}

/// Two-sample z-test of `mean(x) − mean(y)` against `mu` with known standard deviations,
/// like `BSDA::z.test(x, y, mu = mu, sigma.x, sigma.y)`:
/// `z = (x̄ − ȳ − μ) / √(σx²/nx + σy²/ny)`. Needs 1 value per sample.
pub fn z_test_two(
    x: &[f64],
    y: &[f64],
    sigma_x: f64,
    sigma_y: f64,
    mu: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_sigma(sigma_x)?;
    check_sigma(sigma_y)?;
    let (_, sx) = sample(x, 1)?;
    let (_, sy) = sample(y, 1)?;
    let se = (sigma_x * sigma_x / sx.n as f64 + sigma_y * sigma_y / sy.n as f64).sqrt();
    Ok(z_parts(
        "Two-sample z-Test",
        sx.mean - sy.mean,
        se,
        mu,
        vec![sx, sy],
        opts,
    ))
}

/// F test of the variance ratio `var(x)/var(y)` against `ratio`, like R
/// `var.test(x, y, ratio = ratio)`. Needs 2 values per sample.
///
/// `F = (s²x / s²y) / ratio` with `(nx − 1, ny − 1)` degrees of freedom; the estimate is
/// `s²x / s²y` and the interval `est / F-quantiles`.
pub fn var_test(
    x: &[f64],
    y: &[f64],
    ratio: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    if !(ratio > 0.0 && ratio.is_finite()) {
        return Err(StatsError::InvalidParameter(format!(
            "variance ratio must be positive, got {ratio}"
        )));
    }
    let (_, sx) = sample(x, 2)?;
    let (_, sy) = sample(y, 2)?;
    if sx.sd == 0.0 || sy.sd == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let (d1, d2) = (sx.n as f64 - 1.0, sy.n as f64 - 1.0);
    let est = (sx.sd * sx.sd) / (sy.sd * sy.sd);
    let f = est / ratio;
    let dist = FisherSnedecor::new(d1, d2).expect("positive degrees of freedom");
    let c = opts.conf_level;
    let conf_int = match opts.alternative {
        Alternative::TwoSided => {
            let b = (1.0 - c) / 2.0;
            (est / dist.inverse_cdf(1.0 - b), est / dist.inverse_cdf(b))
        }
        Alternative::Less => (0.0, est / dist.inverse_cdf(1.0 - c)),
        Alternative::Greater => (est / dist.inverse_cdf(c), f64::INFINITY),
    };
    Ok(finish(
        Parts {
            method: "F test to compare two variances",
            statistic: f,
            df: vec![d1, d2],
            p_values: PValues::from_tails(dist.cdf(f), dist.sf(f)),
            null_value: ratio,
            estimate: est,
            conf_int: Some(conf_int),
            effect_size: None,
            samples: vec![sx, sy],
            counts: Vec::new(),
        },
        opts,
    ))
}

/// χ² test of one variance against `sigma2`, like `EnvStats::varTest(x, sigma.squared =
/// sigma2)`. Needs 2 values.
///
/// `χ² = (n − 1) s² / σ₀²` with `n − 1` degrees of freedom; the estimate is `s²`.
pub fn chisq_var_test(
    x: &[f64],
    sigma2: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    if !(sigma2 > 0.0 && sigma2.is_finite()) {
        return Err(StatsError::InvalidParameter(format!(
            "null variance must be positive, got {sigma2}"
        )));
    }
    let (_, s) = sample(x, 2)?;
    let df = s.n as f64 - 1.0;
    let est = s.sd * s.sd;
    let ss = df * est;
    let stat = ss / sigma2;
    let dist = ChiSquared::new(df).expect("positive degrees of freedom");
    let c = opts.conf_level;
    let conf_int = match opts.alternative {
        Alternative::TwoSided => {
            let b = (1.0 - c) / 2.0;
            (ss / dist.inverse_cdf(1.0 - b), ss / dist.inverse_cdf(b))
        }
        Alternative::Less => (0.0, ss / dist.inverse_cdf(1.0 - c)),
        Alternative::Greater => (ss / dist.inverse_cdf(c), f64::INFINITY),
    };
    Ok(finish(
        Parts {
            method: "Chi-Squared Test on Variance",
            statistic: stat,
            df: vec![df],
            p_values: PValues::from_tails(dist.cdf(stat), dist.sf(stat)),
            null_value: sigma2,
            estimate: est,
            conf_int: Some(conf_int),
            effect_size: None,
            samples: vec![s],
            counts: Vec::new(),
        },
        opts,
    ))
}

/// Centre of the absolute deviations in [`levene_test`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeveneCenter {
    /// Deviations from the group mean (Levene 1960).
    Mean,
    /// Deviations from the group median (Brown & Forsythe 1974; the default of
    /// `car::leveneTest`).
    #[default]
    Median,
}

/// Finite values of every group with their summaries; needs `per_group` values per group
/// and at least two groups.
fn groups_of(
    groups: &[&[f64]],
    per_group: usize,
) -> Result<(Vec<Vec<f64>>, Vec<SampleSummary>), StatsError> {
    if groups.len() < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "need at least 2 groups, got {}",
            groups.len()
        )));
    }
    let mut values = Vec::with_capacity(groups.len());
    let mut summaries = Vec::with_capacity(groups.len());
    for g in groups {
        let (x, s) = sample(g, per_group)?;
        values.push(x);
        summaries.push(s);
    }
    Ok((values, summaries))
}

fn omnibus(
    method: &'static str,
    statistic: f64,
    df: Vec<f64>,
    p: f64,
    samples: Vec<SampleSummary>,
) -> HypothesisTest {
    let nan = f64::NAN;
    finish(
        Parts {
            method,
            statistic,
            df,
            p_values: PValues {
                two_sided: p,
                less: nan,
                greater: nan,
            },
            null_value: nan,
            estimate: nan,
            conf_int: None,
            effect_size: None,
            samples,
            counts: Vec::new(),
        },
        &TestOptions::default(),
    )
}

/// Levene's test for equal variances of k groups, like
/// `car::leveneTest(y ~ group, center = mean | median)`: the one-way ANOVA F statistic of
/// the absolute deviations from the group centres, with `(k − 1, N − k)` degrees of
/// freedom. Needs 2 groups, 1 value per group and more values than groups.
pub fn levene_test(groups: &[&[f64]], center: LeveneCenter) -> Result<HypothesisTest, StatsError> {
    let (values, samples) = groups_of(groups, 1)?;
    let k = values.len();
    let total: usize = values.iter().map(Vec::len).sum();
    if total <= k {
        return Err(StatsError::TooFewValues {
            needed: k + 1,
            got: total,
        });
    }
    let z: Vec<Vec<f64>> = values
        .iter()
        .zip(&samples)
        .map(|(g, s)| {
            let c = match center {
                LeveneCenter::Mean => s.mean,
                LeveneCenter::Median => {
                    let x = sorted_finite(g);
                    let n = x.len();
                    if n % 2 == 1 {
                        x[n / 2]
                    } else {
                        0.5 * (x[n / 2 - 1] + x[n / 2])
                    }
                }
            };
            g.iter().map(|v| (v - c).abs()).collect()
        })
        .collect();
    let means: Vec<f64> = z
        .iter()
        .map(|g| g.iter().sum::<f64>() / g.len() as f64)
        .collect();
    let grand = z.iter().flatten().sum::<f64>() / total as f64;
    let between: f64 = z
        .iter()
        .zip(&means)
        .map(|(g, m)| g.len() as f64 * (m - grand) * (m - grand))
        .sum();
    let within: f64 = z
        .iter()
        .zip(&means)
        .map(|(g, m)| g.iter().map(|v| (v - m) * (v - m)).sum::<f64>())
        .sum();
    if between == 0.0 && within == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let (d1, d2) = ((k - 1) as f64, (total - k) as f64);
    let f = (between / d1) / (within / d2);
    let p = FisherSnedecor::new(d1, d2)
        .expect("positive degrees of freedom")
        .sf(f);
    let method = match center {
        LeveneCenter::Mean => "Levene's Test for Homogeneity of Variance (center = mean)",
        LeveneCenter::Median => "Levene's Test for Homogeneity of Variance (center = median)",
    };
    Ok(omnibus(method, f, vec![d1, d2], p, samples))
}

/// Bartlett's test for equal variances of k groups, like R `bartlett.test`:
/// `K² = ((N − k) ln s²p − Σ(nᵢ − 1) ln s²ᵢ) / C` with
/// `C = 1 + (Σ 1/(nᵢ − 1) − 1/(N − k)) / (3(k − 1))` and `k − 1` degrees of freedom.
/// Needs 2 groups with 2 values each and no group of equal values.
pub fn bartlett_test(groups: &[&[f64]]) -> Result<HypothesisTest, StatsError> {
    let (_, samples) = groups_of(groups, 2)?;
    if samples.iter().any(|s| s.sd == 0.0) {
        return Err(StatsError::ConstantData);
    }
    let k = samples.len() as f64;
    let dfs: Vec<f64> = samples.iter().map(|s| s.n as f64 - 1.0).collect();
    let df_total: f64 = dfs.iter().sum();
    let pooled = samples
        .iter()
        .zip(&dfs)
        .map(|(s, d)| d * s.sd * s.sd)
        .sum::<f64>()
        / df_total;
    let log_sum: f64 = samples
        .iter()
        .zip(&dfs)
        .map(|(s, d)| d * (s.sd * s.sd).ln())
        .sum();
    let c = 1.0 + (dfs.iter().map(|d| 1.0 / d).sum::<f64>() - 1.0 / df_total) / (3.0 * (k - 1.0));
    let stat = (df_total * pooled.ln() - log_sum) / c;
    let p = ChiSquared::new(k - 1.0)
        .expect("positive degrees of freedom")
        .sf(stat);
    Ok(omnibus(
        "Bartlett test of homogeneity of variances",
        stat,
        vec![k - 1.0],
        p,
        samples,
    ))
}

/// Relative tolerance R uses to collect "no more likely" outcomes of exact tests.
const REL_ERR: f64 = 1.0 + 1e-7;

/// `P(X ≤ k)` with `P(X ≤ −1) = 0`.
fn cdf_below<D: DiscreteCDF<u64, f64>>(d: &D, k: i64) -> f64 {
    if k < 0 { 0.0 } else { d.cdf(k as u64) }
}

/// `P(X ≥ k)`.
fn sf_from<D: DiscreteCDF<u64, f64>>(d: &D, k: u64) -> f64 {
    if k == 0 { 1.0 } else { d.sf(k - 1) }
}

/// p-values and Clopper–Pearson interval of `binom.test(x, n, p)`.
fn binom_core(x: u64, n: u64, p: f64, opts: &TestOptions) -> (PValues, (f64, f64)) {
    let d = Binomial::new(p, n).expect("valid binomial");
    let less = d.cdf(x);
    let greater = sf_from(&d, x);
    let dx = d.pmf(x);
    let m = n as f64 * p;
    let xf = x as f64;
    let two_sided = if xf == m {
        1.0
    } else if xf < m {
        let y = (m.ceil() as u64..=n)
            .filter(|&i| d.pmf(i) <= dx * REL_ERR)
            .count() as u64;
        less + d.sf(n - y)
    } else {
        let y = (0..=m.floor() as u64)
            .filter(|&i| d.pmf(i) <= dx * REL_ERR)
            .count() as i64;
        cdf_below(&d, y - 1) + greater
    };
    let lower = |a: f64| {
        if x == 0 {
            0.0
        } else {
            Beta::new(xf, (n - x) as f64 + 1.0)
                .expect("positive shapes")
                .inverse_cdf(a)
        }
    };
    let upper = |a: f64| {
        if x == n {
            1.0
        } else {
            Beta::new(xf + 1.0, (n - x) as f64)
                .expect("positive shapes")
                .inverse_cdf(1.0 - a)
        }
    };
    let c = opts.conf_level;
    let ci = match opts.alternative {
        Alternative::TwoSided => {
            let a = (1.0 - c) / 2.0;
            (lower(a), upper(a))
        }
        Alternative::Less => (0.0, upper(1.0 - c)),
        Alternative::Greater => (lower(1.0 - c), 1.0),
    };
    (
        PValues {
            two_sided: two_sided.min(1.0),
            less,
            greater,
        },
        ci,
    )
}

fn check_trials(x: u64, n: u64) -> Result<(), StatsError> {
    if n == 0 {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    if x > n {
        return Err(StatsError::InvalidParameter(format!(
            "successes ({x}) exceed trials ({n})"
        )));
    }
    Ok(())
}

/// Exact binomial test of the success probability against `p ∈ [0, 1]`, like R
/// `binom.test(x, n, p)`.
///
/// The two-sided p-value sums the probabilities of all outcomes no more likely than `x`
/// (relative tolerance 10⁻⁷); the interval is Clopper–Pearson. The statistic is `x`.
pub fn binom_test(
    x: u64,
    n: u64,
    p: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_trials(x, n)?;
    if !(0.0..=1.0).contains(&p) {
        return Err(StatsError::InvalidParameter(format!(
            "probability must be in [0, 1], got {p}"
        )));
    }
    let (p_values, ci) = binom_core(x, n, p, opts);
    let est = x as f64 / n as f64;
    Ok(finish(
        Parts {
            method: "Exact binomial test",
            statistic: x as f64,
            df: Vec::new(),
            p_values,
            null_value: p,
            estimate: est,
            conf_int: Some(ci),
            effect_size: None,
            samples: Vec::new(),
            counts: vec![CountSummary {
                count: x,
                size: n as f64,
                estimate: est,
            }],
        },
        opts,
    ))
}

/// p-values of a χ²(df) statistic whose signed root is `z` (prop.test): two-sided from χ²,
/// one-sided from the normal distribution.
fn chi2_signed(stat: f64, df: f64, z: f64) -> PValues {
    let norm = std_normal();
    PValues {
        two_sided: ChiSquared::new(df)
            .expect("positive degrees of freedom")
            .sf(stat),
        less: norm.cdf(z),
        greater: norm.sf(z),
    }
}

fn method_prop(k: usize, correct: bool) -> &'static str {
    match (k, correct) {
        (1, true) => "1-sample proportions test with continuity correction",
        (1, false) => "1-sample proportions test without continuity correction",
        (_, true) => "2-sample test for equality of proportions with continuity correction",
        (_, false) => "2-sample test for equality of proportions without continuity correction",
    }
}

/// One-sample proportion test of `x` successes in `n` trials against `p ∈ (0, 1)`, like R
/// `prop.test(x, n, p, correct = correct)`.
///
/// `X² = (|x − np| − c)² / (np(1 − p))` with the continuity correction
/// `c = min(½, |x − np|)` (or 0) and 1 degree of freedom; one-sided p-values from its
/// signed root. The interval is Wilson's score interval (with continuity correction if
/// `correct`).
pub fn prop_test_one(
    x: u64,
    n: u64,
    p: f64,
    correct: bool,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_trials(x, n)?;
    if !(p > 0.0 && p < 1.0) {
        return Err(StatsError::InvalidParameter(format!(
            "probability must be in (0, 1), got {p}"
        )));
    }
    let (xf, nf) = (x as f64, n as f64);
    let est = xf / nf;
    let dev = (xf - nf * p).abs();
    let yates = if correct { dev.min(0.5) } else { 0.0 };
    let stat = (dev - yates).powi(2) / (nf * p * (1.0 - p));
    let z = (est - p).signum() * stat.sqrt();

    let c = opts.conf_level;
    let q = std_normal().inverse_cdf(if opts.alternative == Alternative::TwoSided {
        (1.0 + c) / 2.0
    } else {
        c
    });
    let z22n = q * q / (2.0 * nf);
    let wilson = |pc: f64, sign: f64| {
        (pc + z22n + sign * q * (pc * (1.0 - pc) / nf + z22n / (2.0 * nf)).sqrt())
            / (1.0 + 2.0 * z22n)
    };
    let pc = est + yates / nf;
    let hi = if pc >= 1.0 { 1.0 } else { wilson(pc, 1.0) };
    let pc = est - yates / nf;
    let lo = if pc <= 0.0 { 0.0 } else { wilson(pc, -1.0) };
    let ci = match opts.alternative {
        Alternative::TwoSided => (lo.max(0.0), hi.min(1.0)),
        Alternative::Less => (0.0, hi.min(1.0)),
        Alternative::Greater => (lo.max(0.0), 1.0),
    };
    Ok(finish(
        Parts {
            method: method_prop(1, correct),
            statistic: stat,
            df: vec![1.0],
            p_values: chi2_signed(stat, 1.0, z),
            null_value: p,
            estimate: est,
            conf_int: Some(ci),
            effect_size: None,
            samples: Vec::new(),
            counts: vec![CountSummary {
                count: x,
                size: nf,
                estimate: est,
            }],
        },
        opts,
    ))
}

/// Two-sample test for equal proportions `x[0]/n[0]` and `x[1]/n[1]`, like R
/// `prop.test(x, n, correct = correct)`.
///
/// Pearson's χ² of the 2×2 table against the pooled proportion (continuity correction
/// `min(½, |Δ| / (1/n₁ + 1/n₂))` per cell if `correct`) with 1 degree of freedom; the
/// estimate is the difference `Δ = p̂₁ − p̂₂` with the Wald interval (widened by the
/// correction). Fails if both samples are all successes or all failures.
pub fn prop_test_two(
    x: [u64; 2],
    n: [u64; 2],
    correct: bool,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_trials(x[0], n[0])?;
    check_trials(x[1], n[1])?;
    let xf = x.map(|v| v as f64);
    let nf = n.map(|v| v as f64);
    let est = [xf[0] / nf[0], xf[1] / nf[1]];
    let pooled = (xf[0] + xf[1]) / (nf[0] + nf[1]);
    if pooled == 0.0 || pooled == 1.0 {
        return Err(StatsError::ConstantData);
    }
    let delta = est[0] - est[1];
    let inv_n = 1.0 / nf[0] + 1.0 / nf[1];
    let yates = if correct {
        (delta.abs() / inv_n).min(0.5)
    } else {
        0.0
    };
    let mut stat = 0.0;
    for i in 0..2 {
        for (obs, e) in [
            (xf[i], nf[i] * pooled),
            (nf[i] - xf[i], nf[i] * (1.0 - pooled)),
        ] {
            stat += ((obs - e).abs() - yates).powi(2) / e;
        }
    }
    let z = delta.signum() * stat.sqrt();

    let c = opts.conf_level;
    let q = std_normal().inverse_cdf(if opts.alternative == Alternative::TwoSided {
        (1.0 + c) / 2.0
    } else {
        c
    });
    let width = q * (est[0] * (1.0 - est[0]) / nf[0] + est[1] * (1.0 - est[1]) / nf[1]).sqrt()
        + yates * inv_n;
    let ci = match opts.alternative {
        Alternative::TwoSided => ((delta - width).max(-1.0), (delta + width).min(1.0)),
        Alternative::Less => (-1.0, (delta + width).min(1.0)),
        Alternative::Greater => ((delta - width).max(-1.0), 1.0),
    };
    Ok(finish(
        Parts {
            method: method_prop(2, correct),
            statistic: stat,
            df: vec![1.0],
            p_values: chi2_signed(stat, 1.0, z),
            null_value: 0.0,
            estimate: delta,
            conf_int: Some(ci),
            effect_size: None,
            samples: Vec::new(),
            counts: (0..2)
                .map(|i| CountSummary {
                    count: x[i],
                    size: nf[i],
                    estimate: est[i],
                })
                .collect(),
        },
        opts,
    ))
}

fn check_rate(name: &str, v: f64) -> Result<(), StatsError> {
    if v > 0.0 && v.is_finite() {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "{name} must be positive, got {v}"
        )))
    }
}

/// Exact test of a Poisson rate: `x` events in time base `t` against the rate `r`, like R
/// `poisson.test(x, t, r)`.
///
/// The two-sided p-value sums the probabilities of all counts no more likely than `x`
/// under `Poisson(r·t)` (relative tolerance 10⁻⁷); the interval for the rate is the exact
/// gamma interval divided by `t`. The statistic is `x`.
pub fn poisson_test_one(
    x: u64,
    t: f64,
    r: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_rate("time base", t)?;
    check_rate("rate", r)?;
    let m = r * t;
    let d = Poisson::new(m).expect("positive mean");
    let less = d.cdf(x);
    let greater = sf_from(&d, x);
    let xf = x as f64;
    let dx = d.pmf(x);
    let two_sided = if xf == m {
        1.0
    } else if xf < m {
        let mut big = (2.0 * m - xf).ceil() as u64;
        while d.pmf(big) > dx {
            big *= 2;
        }
        let y = (m.ceil() as u64..=big)
            .filter(|&i| d.pmf(i) <= dx * REL_ERR)
            .count() as u64;
        less + d.sf(big - y)
    } else {
        let y = (0..=m.floor() as u64)
            .filter(|&i| d.pmf(i) <= dx * REL_ERR)
            .count() as i64;
        cdf_below(&d, y - 1) + greater
    };
    let lower = |a: f64| {
        if x == 0 {
            0.0
        } else {
            Gamma::new(xf, 1.0).expect("positive shape").inverse_cdf(a)
        }
    };
    let upper = |a: f64| {
        Gamma::new(xf + 1.0, 1.0)
            .expect("positive shape")
            .inverse_cdf(1.0 - a)
    };
    let c = opts.conf_level;
    let (lo, hi) = match opts.alternative {
        Alternative::TwoSided => {
            let a = (1.0 - c) / 2.0;
            (lower(a), upper(a))
        }
        Alternative::Less => (0.0, upper(1.0 - c)),
        Alternative::Greater => (lower(1.0 - c), f64::INFINITY),
    };
    let est = xf / t;
    Ok(finish(
        Parts {
            method: "Exact Poisson test",
            statistic: xf,
            df: Vec::new(),
            p_values: PValues {
                two_sided: two_sided.min(1.0),
                less,
                greater,
            },
            null_value: r,
            estimate: est,
            conf_int: Some((lo / t, hi / t)),
            effect_size: None,
            samples: Vec::new(),
            counts: vec![CountSummary {
                count: x,
                size: t,
                estimate: est,
            }],
        },
        opts,
    ))
}

/// Comparison of two Poisson rates: `x[i]` events in time base `t[i]`, testing the rate
/// ratio `(x₁/t₁)/(x₂/t₂)` against `r`, like R `poisson.test(x, t, r)`.
///
/// Conditional on `x₁ + x₂`, `x₁` is binomial with `p = r t₁ / (r t₁ + t₂)`; p-values and
/// interval come from [`binom_test`], the interval mapped to the ratio by
/// `p/(1 − p) · t₂/t₁`. The statistic is `x₁`. Needs at least one event.
pub fn poisson_test_two(
    x: [u64; 2],
    t: [f64; 2],
    r: f64,
    opts: &TestOptions,
) -> Result<HypothesisTest, StatsError> {
    check_conf(opts)?;
    check_rate("time base", t[0])?;
    check_rate("time base", t[1])?;
    check_rate("rate ratio", r)?;
    let n = x[0] + x[1];
    if n == 0 {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    let p = r * t[0] / (r * t[0] + t[1]);
    let (p_values, (lo, hi)) = binom_core(x[0], n, p, opts);
    let to_ratio = |q: f64| q / (1.0 - q) * t[1] / t[0];
    let rates = [x[0] as f64 / t[0], x[1] as f64 / t[1]];
    Ok(finish(
        Parts {
            method: "Comparison of Poisson rates",
            statistic: x[0] as f64,
            df: Vec::new(),
            p_values,
            null_value: r,
            estimate: rates[0] / rates[1],
            conf_int: Some((to_ratio(lo), to_ratio(hi))),
            effect_size: None,
            samples: Vec::new(),
            counts: (0..2)
                .map(|i| CountSummary {
                    count: x[i],
                    size: t[i],
                    estimate: rates[i],
                })
                .collect(),
        },
        opts,
    ))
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

    fn ci(r: &HypothesisTest) -> (f64, f64) {
        r.conf_int.unwrap()
    }

    // R `sleep`: extra by group.
    const SLEEP1: [f64; 10] = [0.7, -1.6, -0.2, -1.2, -0.1, 3.4, 3.7, 0.8, 0.0, 2.0];
    const SLEEP2: [f64; 10] = [1.9, 0.8, 1.1, 0.1, -0.1, 4.4, 5.5, 1.6, 4.6, 3.4];
    // R `mtcars`: mpg for am = 0 and am = 1.
    const MPG_AUTO: [f64; 19] = [
        21.4, 18.7, 18.1, 14.3, 24.4, 22.8, 19.2, 17.8, 16.4, 17.3, 15.2, 10.4, 10.4, 14.7, 21.5,
        15.5, 15.2, 13.3, 19.2,
    ];
    const MPG_MANUAL: [f64; 13] = [
        21.0, 21.0, 22.8, 32.4, 30.4, 33.9, 27.3, 26.0, 30.4, 15.8, 19.7, 15.0, 21.4,
    ];
    // Sums of squared deviations of SLEEP1 / SLEEP2 (by hand): 28.805 and 36.081.
    const SS1: f64 = 28.805;
    const SS2: f64 = 36.081;

    #[test]
    fn welch_t_sleep_and_mtcars() {
        // R: t.test(extra ~ group, data = sleep)
        //   t = -1.8608, df = 17.776, p-value = 0.07939
        //   95 percent confidence interval: -3.3654832  0.2054832
        let r = t_test_two(&SLEEP1, &SLEEP2, 0.0, false, &TestOptions::default()).unwrap();
        assert_close(r.statistic, -1.58 / ((SS1 + SS2) / 90.0).sqrt(), 1e-12);
        printed(r.statistic, "-1.8608");
        printed(r.df[0], "17.776");
        printed(r.p_value, "0.07939");
        printed(ci(&r).0, "-3.3654832");
        printed(ci(&r).1, "0.2054832");
        assert_eq!(r.method, "Welch Two Sample t-test");
        // Cohen's d with the pooled SD (effectsize::cohens_d: -0.83).
        assert_close(
            r.effect_size.unwrap(),
            -1.58 / ((SS1 + SS2) / 18.0).sqrt(),
            1e-12,
        );
        printed(r.effect_size.unwrap(), "-0.83");
        assert_eq!(r.samples[0].n, 10);
        printed(r.samples[1].mean, "2.33");

        // R: t.test(mpg ~ am, data = mtcars)
        //   t = -3.7671, df = 18.332, p-value = 0.001374
        //   95 percent confidence interval: -11.280194  -3.209684
        //   mean in group 0 17.147368, mean in group 1 24.392308
        let r = t_test_two(&MPG_AUTO, &MPG_MANUAL, 0.0, false, &TestOptions::default()).unwrap();
        printed(r.statistic, "-3.7671");
        printed(r.df[0], "18.332");
        printed(r.p_value, "0.001374");
        printed(ci(&r).0, "-11.280194");
        printed(ci(&r).1, "-3.209684");
        printed(r.samples[0].mean, "17.147368");
        printed(r.samples[1].mean, "24.392308");
        // One-sided: the t distribution is symmetric, so p(less) = p(two-sided) / 2.
        let less = t_test_two(
            &MPG_AUTO,
            &MPG_MANUAL,
            0.0,
            false,
            &TestOptions::alternative(Alternative::Less),
        )
        .unwrap();
        assert_close(less.p_value, r.p_value / 2.0, 1e-12);
        assert_close(less.p_values.greater, 1.0 - r.p_value / 2.0, 1e-12);
        assert_eq!(ci(&less).0, f64::NEG_INFINITY);
        assert!(ci(&less).1 < ci(&r).1);
    }

    #[test]
    fn student_and_paired_t_sleep() {
        // R: t.test(extra ~ group, data = sleep, var.equal = TRUE)
        //   t = -1.8608, df = 18, p-value = 0.07919
        //   95 percent confidence interval: -3.363874  0.203874
        let r = t_test_two(&SLEEP1, &SLEEP2, 0.0, true, &TestOptions::default()).unwrap();
        printed(r.statistic, "-1.8608");
        assert_eq!(r.df, vec![18.0]);
        printed(r.p_value, "0.07919");
        printed(ci(&r).0, "-3.363874");
        printed(ci(&r).1, "0.203874");

        // R: with(sleep, t.test(extra[group == 1], extra[group == 2], paired = TRUE))
        //   t = -4.0621, df = 9, p-value = 0.002833
        //   95 percent confidence interval: -2.4598858 -0.7001142
        //   mean difference -1.58
        let r = t_test_paired(&SLEEP1, &SLEEP2, 0.0, &TestOptions::default()).unwrap();
        // Σ(d − d̄)² = 13.616 by hand.
        assert_close(r.statistic, -1.58 / (13.616f64 / 90.0).sqrt(), 1e-12);
        printed(r.statistic, "-4.0621");
        assert_eq!(r.df, vec![9.0]);
        printed(r.p_value, "0.002833");
        printed(ci(&r).0, "-2.4598858");
        printed(ci(&r).1, "-0.7001142");
        assert_close(r.estimate, -1.58, 1e-12);
        assert_close(
            r.effect_size.unwrap(),
            -1.58 / (13.616f64 / 9.0).sqrt(),
            1e-12,
        );
        // Paired, alternative = "greater": p = 1 − p(two-sided)/2.
        let g = t_test_paired(
            &SLEEP1,
            &SLEEP2,
            0.0,
            &TestOptions::alternative(Alternative::Greater),
        )
        .unwrap();
        assert_close(g.p_value, 1.0 - r.p_value / 2.0, 1e-12);
        assert_eq!(ci(&g).1, f64::INFINITY);
        // A NaN drops its pair.
        let mut x = SLEEP1.to_vec();
        x.push(f64::NAN);
        let mut y = SLEEP2.to_vec();
        y.push(1.0);
        let n = t_test_paired(&x, &y, 0.0, &TestOptions::default()).unwrap();
        assert_eq!(n.statistic, r.statistic);
        assert_eq!(n.samples[0].missing, 1);
    }

    #[test]
    fn one_sample_t_closed_form() {
        // R: t.test(c(1, 2, 4), alternative = "greater")
        // x̄ = 7/3, s² = 7/3, se = √7/3, t = √7 with 2 df. For ν = 2 the t distribution
        // has closed forms: P(T > t) = ½ − t / (2√(2 + t²)), q(p) = (2p − 1)/√(2p(1 − p)).
        let r = t_test_one(
            &[1.0, 2.0, 4.0],
            0.0,
            &TestOptions::alternative(Alternative::Greater),
        )
        .unwrap();
        let t = 7f64.sqrt();
        assert_close(r.statistic, t, 1e-12);
        assert_eq!(r.df, vec![2.0]);
        assert_close(r.p_value, 0.5 - t / 6.0, 1e-10);
        printed(r.p_value, "0.05904");
        let q95 = 0.9 / (2.0f64 * 0.95 * 0.05).sqrt();
        assert_close(ci(&r).0, 7.0 / 3.0 - q95 * t / 3.0, 1e-9);
        assert_close(r.effect_size.unwrap(), (7.0f64 / 3.0).sqrt(), 1e-12);

        // R: t.test(c(1, 3), mu = 4, alternative = "less", conf.level = 0.9)
        // x̄ = 2, s = √2, se = 1, t = −2 with 1 df (Cauchy): P(T < t) = ½ + atan(t)/π,
        // q(p) = tan(π(p − ½)).
        let opts = TestOptions {
            alternative: Alternative::Less,
            conf_level: 0.9,
        };
        let r = t_test_one(&[1.0, 3.0, f64::NAN], 4.0, &opts).unwrap();
        assert_close(r.statistic, -2.0, 1e-12);
        let pi = std::f64::consts::PI;
        assert_close(r.p_value, 0.5 + (-2.0f64).atan() / pi, 1e-10);
        assert_close(r.p_values.two_sided, 2.0 * r.p_value, 1e-10);
        assert_close(ci(&r).1, 2.0 + (0.4 * pi).tan(), 1e-9);
        assert_eq!(r.samples[0].missing, 1);
    }

    #[test]
    fn z_tests() {
        // qnorm(0.975) = 1.959963984540054, qnorm(0.05) = -1.6448536269514722 (R).
        let z975 = 1.959963984540054;
        let z05 = -1.6448536269514722;
        // x = (1, 3), σ = √2: x̄ = 2, se = 1. With μ = 2 − z975, z = z975 and the two-sided
        // p-value is 0.05 (BSDA::z.test(c(1, 3), mu = 2 - qnorm(0.975), sigma.x = sqrt(2))).
        let r = z_test_one(
            &[1.0, 3.0],
            2f64.sqrt(),
            2.0 - z975,
            &TestOptions::default(),
        )
        .unwrap();
        assert_close(r.statistic, z975, 1e-12);
        assert_close(r.p_value, 0.05, 1e-8);
        assert_close(r.p_values.greater, 0.025, 1e-8);
        assert_close(ci(&r).0, 2.0 - z975, 1e-9);
        assert_close(ci(&r).1, 2.0 + z975, 1e-9);
        // Two samples: x = (0, 2), y = (5), σx = √2, σy = 1: se = √2, x̄ − ȳ = −4.
        let mu = -4.0 - z05 * 2f64.sqrt();
        let opts = TestOptions::alternative(Alternative::Less);
        let r = z_test_two(&[0.0, 2.0], &[5.0], 2f64.sqrt(), 1.0, mu, &opts).unwrap();
        assert_close(r.statistic, z05, 1e-12);
        assert_close(r.p_value, 0.05, 1e-8);
        assert_close(ci(&r).1, -4.0 - z05 * 2f64.sqrt(), 1e-9);
        assert!(z_test_one(&[1.0], 0.0, 0.0, &TestOptions::default()).is_err());
    }

    #[test]
    fn variance_tests() {
        // R: var.test(extra ~ group, data = sleep)
        //   F = 0.7983, num df = 9, denom df = 9, p-value = 0.7427
        //   95 percent confidence interval: 0.198297 3.214123
        //   ratio of variances 0.7983426
        let r = var_test(&SLEEP1, &SLEEP2, 1.0, &TestOptions::default()).unwrap();
        assert_close(r.statistic, SS1 / SS2, 1e-12);
        printed(r.statistic, "0.7983");
        assert_eq!(r.df, vec![9.0, 9.0]);
        printed(r.p_value, "0.7427");
        printed(ci(&r).0, "0.198297");
        printed(ci(&r).1, "3.214123");
        printed(r.estimate, "0.7983426");

        // F(2, 2) has cdf F/(1 + F) and quantile p/(1 − p).
        // R: var.test(c(1, 2, 4), c(0, 1, 2), alternative = "greater"): F = 7/3.
        let x = [1.0, 2.0, 4.0];
        let y = [0.0, 1.0, 2.0];
        let r = var_test(&x, &y, 1.0, &TestOptions::alternative(Alternative::Greater)).unwrap();
        assert_close(r.statistic, 7.0 / 3.0, 1e-12);
        assert_close(r.p_value, 0.3, 1e-10);
        assert_close(r.p_values.two_sided, 0.6, 1e-10);
        assert_close(ci(&r).0, 7.0 / 3.0 / 19.0, 1e-9);
        let r = var_test(&x, &y, 1.0, &TestOptions::default()).unwrap();
        assert_close(ci(&r).0, 7.0 / 3.0 / 39.0, 1e-9);
        assert_close(ci(&r).1, 7.0 / 3.0 * 39.0, 1e-8);

        // χ²(2) has sf exp(−x/2) and quantile −2 ln(1 − p).
        // EnvStats::varTest(c(1, 2, 4), sigma.squared = 1): χ² = 2 · 7/3.
        let r = chisq_var_test(&x, 1.0, &TestOptions::default()).unwrap();
        assert_close(r.statistic, 14.0 / 3.0, 1e-12);
        assert_close(r.p_values.greater, (-7.0f64 / 3.0).exp(), 1e-10);
        assert_close(r.p_value, 2.0 * (-7.0f64 / 3.0).exp(), 1e-10);
        let q = |p: f64| -2.0 * (1.0 - p).ln();
        assert_close(ci(&r).0, (14.0 / 3.0) / q(0.975), 1e-9);
        assert_close(ci(&r).1, (14.0 / 3.0) / q(0.025), 1e-8);
        let r = chisq_var_test(&x, 10.0, &TestOptions::alternative(Alternative::Less)).unwrap();
        assert_close(r.p_value, 1.0 - (-7.0f64 / 30.0).exp(), 1e-10);
        assert_close(ci(&r).1, (14.0 / 3.0) / q(0.05), 1e-9);
    }

    // R `InsectSprays`: count by spray A–F.
    const SPRAYS: [[f64; 12]; 6] = [
        [10., 7., 20., 14., 14., 12., 10., 23., 17., 20., 14., 13.],
        [11., 17., 21., 11., 16., 14., 17., 17., 19., 21., 7., 13.],
        [0., 1., 7., 2., 3., 1., 2., 1., 3., 0., 1., 4.],
        [3., 5., 12., 6., 4., 3., 5., 5., 5., 5., 2., 4.],
        [3., 5., 3., 5., 3., 6., 1., 1., 3., 2., 6., 4.],
        [11., 9., 15., 22., 15., 16., 13., 10., 26., 26., 24., 13.],
    ];

    #[test]
    fn levene_and_bartlett() {
        let groups: Vec<&[f64]> = SPRAYS.iter().map(|g| g.as_slice()).collect();
        // R: bartlett.test(count ~ spray, data = InsectSprays)
        //   Bartlett's K-squared = 25.96, df = 5, p-value = 9.085e-05
        let r = bartlett_test(&groups).unwrap();
        printed(r.statistic, "25.96");
        assert_eq!(r.df, vec![5.0]);
        printed(r.p_value, "9.085e-05");
        // R: car::leveneTest(count ~ spray, data = InsectSprays)
        //   group  5  3.8214 0.004223 (66 residual df)
        let r = levene_test(&groups, LeveneCenter::Median).unwrap();
        printed(r.statistic, "3.8214");
        assert_eq!(r.df, vec![5.0, 66.0]);
        printed(r.p_value, "0.004223");
        assert!(r.p_values.less.is_nan() && r.conf_int.is_none());

        // By hand, F(2, 2) has sf 1/(1 + F). Groups (0, 1, 5), (4), (9):
        // mean centre: z = (2, 1, 3), 0, 0 → F = (4.8/2)/(2/2) = 2.4;
        // median centre: z = (1, 0, 4), 0, 0 → F = (10/3/2)/(26/3/2) = 5/13.
        let g: [&[f64]; 3] = [&[0.0, 1.0, 5.0], &[4.0], &[9.0]];
        let r = levene_test(&g, LeveneCenter::Mean).unwrap();
        assert_close(r.statistic, 2.4, 1e-12);
        assert_close(r.p_value, 1.0 / 3.4, 1e-10);
        let r = levene_test(&g, LeveneCenter::Median).unwrap();
        assert_close(r.statistic, 5.0 / 13.0, 1e-12);
        assert_close(r.p_value, 13.0 / 18.0, 1e-10);

        // Bartlett by hand: (0, 1), (0, 2), (0, 4) have variances ½, 2, 8 (1 df each);
        // s²p = 3.5, C = 1 + (3 − 1/3)/6 = 13/9, χ²(2) sf = exp(−K²/2).
        let g: [&[f64]; 3] = [&[0.0, 1.0], &[0.0, 2.0], &[0.0, 4.0]];
        let r = bartlett_test(&g).unwrap();
        let k2 = (3.0 * 3.5f64.ln() - 8f64.ln()) * 9.0 / 13.0;
        assert_close(r.statistic, k2, 1e-12);
        assert_close(r.p_value, (-k2 / 2.0).exp(), 1e-10);
    }

    #[test]
    fn binomial_test() {
        // R: binom.test(c(682, 243), p = 3/4)
        //   number of successes = 682, number of trials = 925, p-value = 0.3825
        //   95 percent confidence interval: 0.7076683 0.7654066
        //   probability of success 0.7372973
        let r = binom_test(682, 925, 0.75, &TestOptions::default()).unwrap();
        printed(r.p_value, "0.3825");
        printed(ci(&r).0, "0.7076683");
        printed(ci(&r).1, "0.7654066");
        printed(r.estimate, "0.7372973");
        // Clopper–Pearson limits are Beta quantiles: I_lo(682, 244) = 0.025.
        let lo = Beta::new(682.0, 244.0).unwrap().cdf(ci(&r).0);
        assert_close(lo, 0.025, 1e-9);

        // R: binom.test(7, 20): p-value = 0.2632 = 2 · Σ_{k≤7} C(20, k) / 2²⁰ exactly;
        // alternative = "less": 137980 / 2²⁰.
        let r = binom_test(7, 20, 0.5, &TestOptions::default()).unwrap();
        assert_close(r.p_value, 275960.0 / 1048576.0, 1e-12);
        printed(r.p_value, "0.2632");
        let r = binom_test(7, 20, 0.5, &TestOptions::alternative(Alternative::Less)).unwrap();
        assert_close(r.p_value, 137980.0 / 1048576.0, 1e-12);

        // R: binom.test(0, 10): p-value = 2/1024, CI (0, 1 − 0.025^(1/10)) = (0, 0.3084971).
        let r = binom_test(0, 10, 0.5, &TestOptions::default()).unwrap();
        assert_close(r.p_value, 2.0 / 1024.0, 1e-12);
        assert_eq!(ci(&r).0, 0.0);
        assert_close(ci(&r).1, 1.0 - 0.025f64.powf(0.1), 1e-9);
        printed(ci(&r).1, "0.3084971");
        // R: binom.test(10, 10, alternative = "greater"): p = 1/1024, CI (0.05^(1/10), 1).
        let r = binom_test(10, 10, 0.5, &TestOptions::alternative(Alternative::Greater)).unwrap();
        assert_close(r.p_value, 1.0 / 1024.0, 1e-12);
        assert_close(ci(&r).0, 0.05f64.powf(0.1), 1e-9);
        assert_eq!(ci(&r).1, 1.0);
    }

    #[test]
    fn proportion_tests() {
        // R: prop.test(x = 95, n = 160, p = 0.5, correct = FALSE)
        //   X-squared = 5.625, df = 1, p-value = 0.01771
        //   95 percent confidence interval: 0.5163169 0.6667870
        let r = prop_test_one(95, 160, 0.5, false, &TestOptions::default()).unwrap();
        assert_close(r.statistic, 5.625, 1e-12);
        printed(r.p_value, "0.01771");
        printed(ci(&r).0, "0.5163169");
        printed(ci(&r).1, "0.6667870");
        // alternative = "greater": p = pnorm(−√5.625) = p(two-sided) / 2.
        let g = prop_test_one(
            95,
            160,
            0.5,
            false,
            &TestOptions::alternative(Alternative::Greater),
        )
        .unwrap();
        assert_close(g.p_value, r.p_value / 2.0, 1e-10);
        assert_eq!(ci(&g).1, 1.0);
        // With continuity correction: X² = (15 − ½)² / 40 = 5.25625.
        let r = prop_test_one(95, 160, 0.5, true, &TestOptions::default()).unwrap();
        assert_close(r.statistic, 5.25625, 1e-12);

        // R: prop.test(x = c(490, 400), n = c(500, 500))
        //   X-squared = 80.909, df = 1, p-value < 2.2e-16
        //   95 percent confidence interval: 0.1408536 0.2191464
        let r = prop_test_two([490, 400], [500, 500], true, &TestOptions::default()).unwrap();
        // Pooled p = 0.89; |O − E| = 45 in every cell: 44.5² (2/445 + 2/55).
        assert_close(r.statistic, 44.5 * 44.5 * (2.0 / 445.0 + 2.0 / 55.0), 1e-12);
        printed(r.statistic, "80.909");
        assert!(r.p_value < 2.2e-16);
        printed(ci(&r).0, "0.1408536");
        printed(ci(&r).1, "0.2191464");
        assert_close(r.estimate, 0.18, 1e-12);
        // Without correction the statistic is 45² (2/445 + 2/55) and the interval the
        // plain Wald interval; one-sided "less" is near 1.
        let opts = TestOptions::alternative(Alternative::Less);
        let r = prop_test_two([490, 400], [500, 500], false, &opts).unwrap();
        assert_close(r.statistic, 45.0 * 45.0 * (2.0 / 445.0 + 2.0 / 55.0), 1e-12);
        assert_close(r.p_value, 1.0, 1e-12);
        let z95 = 1.6448536269514722;
        let w = z95 * (0.98f64 * 0.02 / 500.0 + 0.8 * 0.2 / 500.0).sqrt();
        assert_close(ci(&r).1, 0.18 + w, 1e-9);
        assert_eq!(ci(&r).0, -1.0);
    }

    #[test]
    fn poisson_tests() {
        // R: poisson.test(137, 24.19893)
        //   number of events = 137, time base = 24.199, p-value < 2.2e-16
        //   95 percent confidence interval: 4.753125 6.692709
        //   event rate 5.661407
        let r = poisson_test_one(137, 24.19893, 1.0, &TestOptions::default()).unwrap();
        assert!(r.p_value < 2.2e-16);
        printed(ci(&r).0, "4.753125");
        printed(ci(&r).1, "6.692709");
        printed(r.estimate, "5.661407");

        // R: poisson.test(0, 2): m = 2, the counts ≥ 4 are no more likely than 0, so
        // p = e⁻² + P(X ≥ 4) = 1 − (16/3) e⁻²; CI (0, −ln(0.025)/2).
        let r = poisson_test_one(0, 2.0, 1.0, &TestOptions::default()).unwrap();
        assert_close(r.p_value, 1.0 - 16.0 / 3.0 * (-2.0f64).exp(), 1e-12);
        assert_close(ci(&r).1, -(0.025f64.ln()) / 2.0, 1e-9);
        // R: poisson.test(1, 1, r = 3, alternative = "less"): p = ppois(1, 3) = 4 e⁻³;
        // the upper limit u solves P(Gamma(2) ≤ u) = 1 − e⁻ᵘ(1 + u) = 0.95.
        let r =
            poisson_test_one(1, 1.0, 3.0, &TestOptions::alternative(Alternative::Less)).unwrap();
        assert_close(r.p_value, 4.0 * (-3.0f64).exp(), 1e-12);
        let u = ci(&r).1;
        assert_close(1.0 - (-u).exp() * (1.0 + u), 0.95, 1e-10);

        // R: poisson.test(c(11, 6 + 8 + 7), c(800, 1083 + 1050 + 878))
        //   count1 = 11, expected count1 = 6.7174, p-value = 0.07967
        //   95 percent confidence interval: 0.8584264 4.2772659
        //   rate ratio 1.971488
        let r = poisson_test_two([11, 21], [800.0, 3011.0], 1.0, &TestOptions::default()).unwrap();
        assert_eq!(r.statistic, 11.0);
        printed(r.p_value, "0.07967");
        printed(ci(&r).0, "0.8584264");
        printed(ci(&r).1, "4.2772659");
        printed(r.estimate, "1.971488");
        // One-sided: P(X₁ ≥ 11) with X₁ ~ Bin(32, 800/3811).
        let g = poisson_test_two(
            [11, 21],
            [800.0, 3011.0],
            1.0,
            &TestOptions::alternative(Alternative::Greater),
        )
        .unwrap();
        let b = Binomial::new(800.0 / 3811.0, 32).unwrap();
        assert_close(g.p_value, b.sf(10), 1e-12);
        assert_eq!(ci(&g).1, f64::INFINITY);
    }

    #[test]
    fn errors() {
        let o = TestOptions::default();
        assert_eq!(
            t_test_one(&[1.0, f64::NAN], 0.0, &o),
            Err(StatsError::TooFewValues { needed: 2, got: 1 })
        );
        assert_eq!(
            t_test_one(&[2.0, 2.0, 2.0], 0.0, &o),
            Err(StatsError::ConstantData)
        );
        assert_eq!(
            t_test_two(&[1.0], &[1.0, 2.0], 0.0, false, &o),
            Err(StatsError::TooFewValues { needed: 2, got: 1 })
        );
        assert!(t_test_two(&[1.0], &[1.0, 2.0], 0.0, true, &o).is_ok());
        assert_eq!(
            t_test_paired(&[1.0, 2.0], &[1.0], 0.0, &o),
            Err(StatsError::LengthMismatch { a: 2, b: 1 })
        );
        let bad = TestOptions {
            conf_level: 1.0,
            ..o
        };
        assert!(matches!(
            t_test_one(&[1.0, 2.0], 0.0, &bad),
            Err(StatsError::InvalidParameter(_))
        ));
        assert!(var_test(&[1.0, 1.0], &[1.0, 2.0], 1.0, &o).is_err());
        assert!(bartlett_test(&[&[1.0, 2.0]]).is_err());
        assert!(bartlett_test(&[&[1.0, 2.0], &[3.0]]).is_err());
        assert!(levene_test(&[&[1.0], &[2.0]], LeveneCenter::Mean).is_err());
        assert!(binom_test(3, 2, 0.5, &o).is_err());
        assert!(binom_test(0, 0, 0.5, &o).is_err());
        assert!(prop_test_one(1, 2, 1.0, true, &o).is_err());
        assert_eq!(
            prop_test_two([0, 0], [5, 5], true, &o),
            Err(StatsError::ConstantData)
        );
        assert!(poisson_test_one(1, 0.0, 1.0, &o).is_err());
        assert!(poisson_test_two([0, 0], [1.0, 1.0], 1.0, &o).is_err());
    }
}
