//! Probability distributions with pdf/pmf, cdf and quantile (STA-02), a thin layer over
//! `statrs` with one parameter convention.
//!
//! # Parameters and their scipy equivalents
//!
//! | Variant | Parameters | scipy.stats |
//! |---|---|---|
//! | [`Distribution::Normal`] | `mean`, `sd` | `norm(loc=mean, scale=sd)` |
//! | [`Distribution::LogNormal`] | `mu`, `sigma` of `ln x` | `lognorm(s=sigma, scale=exp(mu))` |
//! | [`Distribution::Exponential`] | `scale` (= 1/rate) | `expon(scale=scale)` |
//! | [`Distribution::Gamma`] | `shape`, `scale` | `gamma(a=shape, scale=scale)` |
//! | [`Distribution::Weibull`] | `shape`, `scale` | `weibull_min(c=shape, scale=scale)` |
//! | [`Distribution::Beta`] | `a`, `b` | `beta(a, b)` |
//! | [`Distribution::Uniform`] | `low`, `high` | `uniform(loc=low, scale=high-low)` |
//! | [`Distribution::Poisson`] | `lambda` | `poisson(mu=lambda)` |
//! | [`Distribution::Binomial`] | `n`, `p` | `binom(n, p)` |
//! | [`Distribution::StudentT`] | `df` | `t(df)` |
//! | [`Distribution::ChiSquared`] | `df` | `chi2(df)` |
//! | [`Distribution::F`] | `dfn`, `dfd` | `f(dfn, dfd)` |
//!
//! Location is 0 for all distributions with a lower bound (no three-parameter forms).
//! Invalid parameters make every method return NaN; [`Distribution::validate`] says why.
//! For the discrete distributions [`Distribution::pdf`] is the probability mass at integer
//! `x` (0 elsewhere) and [`Distribution::cdf`] is the step function `P(X ≤ x)`.

use statrs::distribution::{
    Beta, Binomial, ChiSquared, Continuous, ContinuousCDF, Discrete, DiscreteCDF, Exp,
    FisherSnedecor, Gamma, LogNormal, Normal, Poisson, StudentsT, Uniform, Weibull,
};

use crate::fit::{student_t_quantile, student_t_sf};
use statrs::function::gamma::gamma;

use super::StatsError;

/// A univariate probability distribution with its parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Distribution {
    /// Normal (Gaussian) distribution.
    Normal {
        /// Mean μ.
        mean: f64,
        /// Standard deviation σ > 0.
        sd: f64,
    },
    /// Log-normal distribution: `ln X` is normal with mean `mu` and SD `sigma`.
    LogNormal {
        /// Mean of `ln X`.
        mu: f64,
        /// Standard deviation of `ln X`, > 0.
        sigma: f64,
    },
    /// Exponential distribution with density `exp(−x/scale)/scale` for `x ≥ 0`.
    Exponential {
        /// Scale (mean) > 0; the rate is `1/scale`.
        scale: f64,
    },
    /// Gamma distribution with density `x^{k−1} e^{−x/θ} / (Γ(k) θ^k)`.
    Gamma {
        /// Shape k > 0.
        shape: f64,
        /// Scale θ > 0.
        scale: f64,
    },
    /// Weibull distribution with cdf `1 − exp(−(x/λ)^k)` for `x ≥ 0`.
    Weibull {
        /// Shape k > 0.
        shape: f64,
        /// Scale λ > 0.
        scale: f64,
    },
    /// Beta distribution on `[0, 1]`.
    Beta {
        /// First shape parameter α > 0.
        a: f64,
        /// Second shape parameter β > 0.
        b: f64,
    },
    /// Continuous uniform distribution on `[low, high]`.
    Uniform {
        /// Lower bound.
        low: f64,
        /// Upper bound > low.
        high: f64,
    },
    /// Poisson distribution (discrete, `x = 0, 1, 2, …`).
    Poisson {
        /// Mean λ > 0.
        lambda: f64,
    },
    /// Binomial distribution (discrete, `x = 0 … n`).
    Binomial {
        /// Number of trials.
        n: u64,
        /// Success probability in `[0, 1]`.
        p: f64,
    },
    /// Student's t distribution (standard: location 0, scale 1).
    StudentT {
        /// Degrees of freedom > 0.
        df: f64,
    },
    /// χ² distribution.
    ChiSquared {
        /// Degrees of freedom > 0.
        df: f64,
    },
    /// Fisher–Snedecor F distribution.
    F {
        /// Numerator degrees of freedom > 0.
        dfn: f64,
        /// Denominator degrees of freedom > 0.
        dfd: f64,
    },
}

/// Object-safe view of a statrs continuous distribution.
trait Cont {
    fn pdf(&self, x: f64) -> f64;
    fn ln_pdf(&self, x: f64) -> f64;
    fn cdf(&self, x: f64) -> f64;
    fn sf(&self, x: f64) -> f64;
    fn quantile(&self, p: f64) -> f64;
}

impl<T: Continuous<f64, f64> + ContinuousCDF<f64, f64>> Cont for T {
    fn pdf(&self, x: f64) -> f64 {
        Continuous::pdf(self, x)
    }
    fn ln_pdf(&self, x: f64) -> f64 {
        Continuous::ln_pdf(self, x)
    }
    fn cdf(&self, x: f64) -> f64 {
        ContinuousCDF::cdf(self, x)
    }
    fn sf(&self, x: f64) -> f64 {
        ContinuousCDF::sf(self, x)
    }
    fn quantile(&self, p: f64) -> f64 {
        self.inverse_cdf(p)
    }
}

/// Student's t with the tail and quantile of [`student_t_sf`] and [`student_t_quantile`]
/// (statrs drifts for large df: t₀.₉₇₅ = 1.8266 instead of 1.95996 at 10⁷).
struct StudentTAccurate(StudentsT);

impl Cont for StudentTAccurate {
    fn pdf(&self, x: f64) -> f64 {
        Continuous::pdf(&self.0, x)
    }
    fn ln_pdf(&self, x: f64) -> f64 {
        Continuous::ln_pdf(&self.0, x)
    }
    fn cdf(&self, x: f64) -> f64 {
        student_t_sf(-x, self.0.freedom())
    }
    fn sf(&self, x: f64) -> f64 {
        student_t_sf(x, self.0.freedom())
    }
    fn quantile(&self, p: f64) -> f64 {
        match p {
            0.0 => f64::NEG_INFINITY,
            1.0 => f64::INFINITY,
            _ => student_t_quantile(p, self.0.freedom()),
        }
    }
}

/// The F distribution with a quantile found from its cdf: statrs' inversion is inaccurate for
/// a large denominator df and does not return at all for 10⁷. The upper tail is
/// [`crate::fit::f_sf`].
struct FAccurate(FisherSnedecor);

impl Cont for FAccurate {
    fn pdf(&self, x: f64) -> f64 {
        Continuous::pdf(&self.0, x)
    }
    fn ln_pdf(&self, x: f64) -> f64 {
        Continuous::ln_pdf(&self.0, x)
    }
    fn cdf(&self, x: f64) -> f64 {
        ContinuousCDF::cdf(&self.0, x)
    }
    fn sf(&self, x: f64) -> f64 {
        crate::fit::f_sf(x, self.0.freedom_1(), self.0.freedom_2())
    }
    fn quantile(&self, p: f64) -> f64 {
        positive_quantile(self, p)
    }
}

/// Quantile of a distribution on `[0, ∞)` with an increasing cdf: brackets by halving and
/// doubling from 1, then Newton steps that fall back to bisection when they leave the
/// bracket. The upper half solves `sf(x) = 1 − p`, which keeps the tail resolution.
fn positive_quantile(d: &dyn Cont, p: f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    let upper = p > 0.5;
    // Increasing in x, zero at the quantile.
    let g = |x: f64| {
        if upper {
            (1.0 - p) - d.sf(x)
        } else {
            d.cdf(x) - p
        }
    };
    let (mut a, mut b) = (1.0, 1.0);
    while g(a) > 0.0 {
        a *= 0.5;
        if a < f64::MIN_POSITIVE {
            return 0.0;
        }
    }
    while g(b) < 0.0 {
        b *= 2.0;
        if !b.is_finite() {
            return f64::INFINITY;
        }
    }
    if a == b {
        return a;
    }
    let mut x = 0.5 * (a + b);
    for _ in 0..200 {
        let gx = g(x);
        if gx == 0.0 || gx.is_nan() {
            break;
        }
        if gx < 0.0 {
            a = x;
        } else {
            b = x;
        }
        let mut next = x - gx / d.pdf(x);
        if !(next > a && next < b) {
            next = 0.5 * (a + b);
        }
        let done = (next - x).abs() <= 2.0 * f64::EPSILON * next.abs();
        x = next;
        if done || next <= a || next >= b {
            break;
        }
    }
    x
}

/// Object-safe view of a statrs discrete distribution on `0, 1, 2, …`.
trait Disc {
    fn pmf(&self, k: u64) -> f64;
    fn ln_pmf(&self, k: u64) -> f64;
    fn cdf(&self, k: u64) -> f64;
    fn sf(&self, k: u64) -> f64;
}

impl<T: Discrete<u64, f64> + DiscreteCDF<u64, f64>> Disc for T {
    fn pmf(&self, k: u64) -> f64 {
        Discrete::pmf(self, k)
    }
    fn ln_pmf(&self, k: u64) -> f64 {
        Discrete::ln_pmf(self, k)
    }
    fn cdf(&self, k: u64) -> f64 {
        DiscreteCDF::cdf(self, k)
    }
    fn sf(&self, k: u64) -> f64 {
        DiscreteCDF::sf(self, k)
    }
}

enum Built {
    C(Box<dyn Cont>),
    /// The distribution and its largest value (`u64::MAX` if unbounded).
    D(Box<dyn Disc>, u64),
}

/// `x` as a support point of a discrete distribution, if it is a non-negative integer.
fn as_count(x: f64) -> Option<u64> {
    (x >= 0.0 && x.fract() == 0.0 && x < 1.8e19).then_some(x as u64)
}

impl Distribution {
    /// Short English name, e.g. "Normal".
    pub fn name(&self) -> &'static str {
        match self {
            Distribution::Normal { .. } => "Normal",
            Distribution::LogNormal { .. } => "Log-normal",
            Distribution::Exponential { .. } => "Exponential",
            Distribution::Gamma { .. } => "Gamma",
            Distribution::Weibull { .. } => "Weibull",
            Distribution::Beta { .. } => "Beta",
            Distribution::Uniform { .. } => "Uniform",
            Distribution::Poisson { .. } => "Poisson",
            Distribution::Binomial { .. } => "Binomial",
            Distribution::StudentT { .. } => "Student t",
            Distribution::ChiSquared { .. } => "Chi-squared",
            Distribution::F { .. } => "F",
        }
    }

    /// Parameter names and values, in the order of the variant's fields.
    pub fn params(&self) -> Vec<(&'static str, f64)> {
        match *self {
            Distribution::Normal { mean, sd } => vec![("mean", mean), ("sd", sd)],
            Distribution::LogNormal { mu, sigma } => vec![("mu", mu), ("sigma", sigma)],
            Distribution::Exponential { scale } => vec![("scale", scale)],
            Distribution::Gamma { shape, scale } | Distribution::Weibull { shape, scale } => {
                vec![("shape", shape), ("scale", scale)]
            }
            Distribution::Beta { a, b } => vec![("a", a), ("b", b)],
            Distribution::Uniform { low, high } => vec![("low", low), ("high", high)],
            Distribution::Poisson { lambda } => vec![("lambda", lambda)],
            Distribution::Binomial { n, p } => vec![("n", n as f64), ("p", p)],
            Distribution::StudentT { df } | Distribution::ChiSquared { df } => vec![("df", df)],
            Distribution::F { dfn, dfd } => vec![("dfn", dfn), ("dfd", dfd)],
        }
    }

    /// Whether the distribution is discrete (Poisson, Binomial).
    pub fn is_discrete(&self) -> bool {
        matches!(
            self,
            Distribution::Poisson { .. } | Distribution::Binomial { .. }
        )
    }

    /// Checks the parameters; fails with [`StatsError::InvalidParameter`] naming the bad one.
    pub fn validate(&self) -> Result<(), StatsError> {
        self.build().map(|_| ())
    }

    fn build(&self) -> Result<Built, StatsError> {
        let bad = |e: &dyn std::fmt::Display| {
            StatsError::InvalidParameter(format!("{} distribution: {e}", self.name()))
        };
        fn c<T: Cont + 'static, E: std::fmt::Display>(
            r: Result<T, E>,
            bad: impl Fn(&dyn std::fmt::Display) -> StatsError,
        ) -> Result<Built, StatsError> {
            r.map(|d| Built::C(Box::new(d))).map_err(|e| bad(&e))
        }
        let positive = |name: &str, v: f64| {
            if v > 0.0 && v.is_finite() {
                Ok(v)
            } else {
                Err(StatsError::InvalidParameter(format!(
                    "{} distribution: {name} must be positive, got {v}",
                    self.name()
                )))
            }
        };
        match *self {
            Distribution::Normal { mean, sd } => c(Normal::new(mean, sd), bad),
            Distribution::LogNormal { mu, sigma } => c(LogNormal::new(mu, sigma), bad),
            Distribution::Exponential { scale } => {
                c(Exp::new(1.0 / positive("scale", scale)?), bad)
            }
            Distribution::Gamma { shape, scale } => {
                c(Gamma::new(shape, 1.0 / positive("scale", scale)?), bad)
            }
            Distribution::Weibull { shape, scale } => c(Weibull::new(shape, scale), bad),
            Distribution::Beta { a, b } => c(Beta::new(a, b), bad),
            Distribution::Uniform { low, high } => c(Uniform::new(low, high), bad),
            Distribution::StudentT { df } => {
                c(StudentsT::new(0.0, 1.0, df).map(StudentTAccurate), bad)
            }
            Distribution::ChiSquared { df } => c(ChiSquared::new(positive("df", df)?), bad),
            Distribution::F { dfn, dfd } => c(FisherSnedecor::new(dfn, dfd).map(FAccurate), bad),
            Distribution::Poisson { lambda } => Poisson::new(lambda)
                .map(|d| Built::D(Box::new(d), u64::MAX))
                .map_err(|e| bad(&e)),
            Distribution::Binomial { n, p } => Binomial::new(p, n)
                .map(|d| Built::D(Box::new(d), n))
                .map_err(|e| bad(&e)),
        }
    }

    /// Probability density at `x` (probability mass for discrete distributions).
    pub fn pdf(&self, x: f64) -> f64 {
        match self.build() {
            Ok(Built::C(d)) => d.pdf(x),
            Ok(Built::D(d, _)) => as_count(x).map_or(0.0, |k| d.pmf(k)),
            Err(_) => f64::NAN,
        }
    }

    /// Natural logarithm of [`Distribution::pdf`] (−∞ outside the support).
    pub fn ln_pdf(&self, x: f64) -> f64 {
        match self.build() {
            Ok(Built::C(d)) => d.ln_pdf(x),
            Ok(Built::D(d, _)) => as_count(x).map_or(f64::NEG_INFINITY, |k| d.ln_pmf(k)),
            Err(_) => f64::NAN,
        }
    }

    /// Cumulative distribution function `P(X ≤ x)`.
    pub fn cdf(&self, x: f64) -> f64 {
        match self.build() {
            Ok(Built::C(d)) => d.cdf(x),
            Ok(Built::D(d, max)) => discrete_at(x, max, |k| d.cdf(k), 0.0, 1.0),
            Err(_) => f64::NAN,
        }
    }

    /// Survival function `P(X > x) = 1 − cdf(x)`, accurate in the upper tail.
    pub fn sf(&self, x: f64) -> f64 {
        match self.build() {
            Ok(Built::C(d)) => d.sf(x),
            Ok(Built::D(d, max)) => discrete_at(x, max, |k| d.sf(k), 1.0, 0.0),
            Err(_) => f64::NAN,
        }
    }

    /// Quantile (inverse cdf, scipy's `ppf`) for `p ∈ [0, 1]`, NaN otherwise.
    ///
    /// For discrete distributions this is the smallest `k` with `cdf(k) ≥ p` (scipy returns
    /// −1 for `p = 0`; this returns 0).
    pub fn quantile(&self, p: f64) -> f64 {
        if !(0.0..=1.0).contains(&p) {
            return f64::NAN;
        }
        match self.build() {
            Ok(Built::C(d)) => d.quantile(p),
            Ok(Built::D(d, max)) => discrete_quantile(&*d, max, p),
            Err(_) => f64::NAN,
        }
    }

    /// Mean of the distribution (NaN where undefined, e.g. Student t with df ≤ 1).
    pub fn mean(&self) -> f64 {
        if self.validate().is_err() {
            return f64::NAN;
        }
        match *self {
            Distribution::Normal { mean, .. } => mean,
            Distribution::LogNormal { mu, sigma } => (mu + 0.5 * sigma * sigma).exp(),
            Distribution::Exponential { scale } => scale,
            Distribution::Gamma { shape, scale } => shape * scale,
            Distribution::Weibull { shape, scale } => scale * gamma(1.0 + 1.0 / shape),
            Distribution::Beta { a, b } => a / (a + b),
            Distribution::Uniform { low, high } => 0.5 * (low + high),
            Distribution::Poisson { lambda } => lambda,
            Distribution::Binomial { n, p } => n as f64 * p,
            Distribution::StudentT { df } => {
                if df > 1.0 {
                    0.0
                } else {
                    f64::NAN
                }
            }
            Distribution::ChiSquared { df } => df,
            Distribution::F { dfd, .. } => {
                if dfd > 2.0 {
                    dfd / (dfd - 2.0)
                } else {
                    f64::NAN
                }
            }
        }
    }

    /// Variance of the distribution (NaN where undefined, +∞ where infinite).
    pub fn variance(&self) -> f64 {
        if self.validate().is_err() {
            return f64::NAN;
        }
        match *self {
            Distribution::Normal { sd, .. } => sd * sd,
            Distribution::LogNormal { mu, sigma } => {
                let s2 = sigma * sigma;
                s2.exp_m1() * (2.0 * mu + s2).exp()
            }
            Distribution::Exponential { scale } => scale * scale,
            Distribution::Gamma { shape, scale } => shape * scale * scale,
            Distribution::Weibull { shape, scale } => {
                let g1 = gamma(1.0 + 1.0 / shape);
                scale * scale * (gamma(1.0 + 2.0 / shape) - g1 * g1)
            }
            Distribution::Beta { a, b } => a * b / ((a + b) * (a + b) * (a + b + 1.0)),
            Distribution::Uniform { low, high } => (high - low) * (high - low) / 12.0,
            Distribution::Poisson { lambda } => lambda,
            Distribution::Binomial { n, p } => n as f64 * p * (1.0 - p),
            Distribution::StudentT { df } => {
                if df > 2.0 {
                    df / (df - 2.0)
                } else if df > 1.0 {
                    f64::INFINITY
                } else {
                    f64::NAN
                }
            }
            Distribution::ChiSquared { df } => 2.0 * df,
            Distribution::F { dfn, dfd } => {
                if dfd > 4.0 {
                    2.0 * dfd * dfd * (dfn + dfd - 2.0)
                        / (dfn * (dfd - 2.0) * (dfd - 2.0) * (dfd - 4.0))
                } else if dfd > 2.0 {
                    f64::INFINITY
                } else {
                    f64::NAN
                }
            }
        }
    }
}

/// A discrete step function at real `x`: `below` for x < 0, `above` past the largest value,
/// else `f(⌊x⌋)`.
fn discrete_at(x: f64, max: u64, f: impl Fn(u64) -> f64, below: f64, above: f64) -> f64 {
    if x.is_nan() {
        f64::NAN
    } else if x < 0.0 {
        below
    } else if x >= max as f64 {
        if max == u64::MAX { above } else { f(max) }
    } else {
        f(x.floor() as u64)
    }
}

/// Smallest `k ≤ max` with `cdf(k) ≥ p` (a relative tolerance of a few ulps forgives
/// rounding in the cdf).
fn discrete_quantile(d: &dyn Disc, max: u64, p: f64) -> f64 {
    let target = p * (1.0 - 64.0 * f64::EPSILON);
    if p == 1.0 {
        return if max == u64::MAX {
            f64::INFINITY
        } else {
            max as f64
        };
    }
    if d.cdf(0) >= target {
        return 0.0;
    }
    // Bracket: cdf(lo) < target ≤ cdf(hi).
    let (mut lo, mut hi) = (0u64, 1u64);
    while hi < max && d.cdf(hi) < target {
        lo = hi;
        hi = hi.saturating_mul(2).min(max);
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if d.cdf(mid) >= target {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi as f64
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    #[test]
    fn normal_and_lognormal() {
        let n = Distribution::Normal { mean: 0.0, sd: 1.0 };
        // scipy.stats.norm.cdf(1.96), norm.ppf(0.975), norm.pdf(0)
        // (statrs' erfc agrees with scipy to about 1e-12 here.)
        assert_close(n.cdf(1.96), 0.9750021048517795, 1e-11);
        assert_close(n.quantile(0.975), 1.959963984540054, 1e-12);
        assert_close(n.pdf(0.0), 0.3989422804014327, 1e-15);
        assert_close(n.sf(5.0), 2.866515718791939e-07, 1e-10);
        let ln = Distribution::LogNormal {
            mu: 1.0,
            sigma: 0.5,
        };
        assert_close(ln.cdf(1f64.exp()), 0.5, 1e-14);
        // lognorm(s=0.5, scale=e).mean() = exp(1.125)
        assert_close(ln.mean(), 1.125f64.exp(), 1e-14);
        assert_close(ln.quantile(ln.cdf(4.0)), 4.0, 1e-10);
    }

    #[test]
    fn exponential_gamma_weibull_beta_uniform() {
        // expon(scale=2).cdf(1) = 1 − e^{−1/2}
        let e = Distribution::Exponential { scale: 2.0 };
        assert_close(e.cdf(1.0), 0.3934693402873666, 1e-15);
        assert_eq!((e.mean(), e.variance()), (2.0, 4.0));
        // gamma(a=2, scale=3).pdf(4) = 4 e^{−4/3} / 9
        let g = Distribution::Gamma {
            shape: 2.0,
            scale: 3.0,
        };
        assert_close(g.pdf(4.0), 4.0 * (-4.0f64 / 3.0).exp() / 9.0, 1e-14);
        assert_close(g.quantile(g.cdf(5.0)), 5.0, 1e-8);
        assert_close(g.variance(), 18.0, 1e-15);
        // weibull_min(c=2, scale=3).cdf(3) = 1 − e^{−1}; mean = 3 Γ(1.5) = 3√π/2
        let w = Distribution::Weibull {
            shape: 2.0,
            scale: 3.0,
        };
        assert_close(w.cdf(3.0), 1.0 - (-1.0f64).exp(), 1e-15);
        assert_close(w.mean(), 1.5 * std::f64::consts::PI.sqrt(), 1e-13);
        // beta(2, 3).cdf(0.5) = 0.6875 (= 12 (x²/2 − 2x³/3 + x⁴/4))
        let b = Distribution::Beta { a: 2.0, b: 3.0 };
        assert_close(b.cdf(0.5), 0.6875, 1e-14);
        assert_close(b.quantile(0.6875), 0.5, 1e-10);
        assert_close(b.variance(), 6.0 / (25.0 * 6.0), 1e-15);
        let u = Distribution::Uniform {
            low: 1.0,
            high: 3.0,
        };
        assert_eq!((u.cdf(2.0), u.pdf(2.0), u.quantile(0.25)), (0.5, 0.5, 1.5));
    }

    #[test]
    fn sampling_distributions() {
        // scipy.stats.t.ppf(0.975, 10), chi2.ppf(0.95, 1), f.ppf(0.95, 5, 10)
        assert_close(
            Distribution::StudentT { df: 10.0 }.quantile(0.975),
            2.2281388519649385,
            1e-9,
        );
        let c = Distribution::ChiSquared { df: 1.0 };
        assert_close(c.quantile(0.95), 3.841458820694124, 1e-9);
        assert_close(
            Distribution::ChiSquared { df: 2.0 }.sf(3.0),
            (-1.5f64).exp(),
            1e-14,
        );
        let f = Distribution::F {
            dfn: 5.0,
            dfd: 10.0,
        };
        assert_close(f.quantile(0.95), 3.325834530413011, 1e-8);
        assert_close(f.mean(), 1.25, 1e-15);
        assert!(Distribution::StudentT { df: 1.0 }.mean().is_nan());
        assert_eq!(Distribution::StudentT { df: 1.5 }.variance(), f64::INFINITY);
    }

    #[test]
    fn t_and_f_for_large_df() {
        // t₀.₉₇₅(10⁷) = z + (z³ + z)/(4ν) + … (A&S 26.7.5), z = 1.959963984540054;
        // statrs gave 1.8266.
        let t = Distribution::StudentT { df: 1e7 };
        assert_close(t.quantile(0.975), 1.959964221767, 1e-11);
        // (statrs' erfc, used for both, is good to about 1e-12.)
        assert_close(t.cdf(t.quantile(0.975)), 0.975, 1e-11);
        // P(T > 2.5) for ν = 10⁷ from A&S 26.7.8 (error O(ν⁻²) = 10⁻¹⁴):
        // Φ̄(2.5 (1 − 1/(4ν)) / √(1 + 2.5²/(2ν))).
        assert_close(t.sf(2.5), 6.209673268025985e-3, 1e-11);
        // F(1, ν) = t²(ν): f.ppf(0.95, 1, ν) = t.ppf(0.975, ν)². statrs drifted from
        // ν ≈ 5·10⁴ on and did not return at all for 10⁷.
        for dfd in [10.0, 5e4, 1e6, 1e7] {
            let f = Distribution::F { dfn: 1.0, dfd };
            let q = student_t_quantile(0.975, dfd);
            assert_close(f.quantile(0.95), q * q, 1e-10);
            assert_close(f.sf(q * q), 0.05, 1e-10);
        }
        // F(5, ν) → χ²₅/5 for ν → ∞: chi2.ppf(0.95, 5) / 5 = 2.2140995387032703.
        let f = Distribution::F { dfn: 5.0, dfd: 1e7 };
        assert_close(f.quantile(0.95), 2.2140995387032703, 1e-6);
        assert_close(f.cdf(f.quantile(0.3)), 0.3, 1e-12);
        assert_eq!(f.quantile(1.0), f64::INFINITY);
        assert_eq!(t.quantile(0.0), f64::NEG_INFINITY);
    }

    #[test]
    fn f_tail_for_large_dfd_and_dfn_above_one() {
        use statrs::function::erf::erfc;
        use std::f64::consts::PI;
        let sf = |dfn: f64, dfd: f64, x: f64| Distribution::F { dfn, dfd }.sf(x);
        for dfd in [1e5f64, 1e7, 1e9] {
            for x in [0.05f64, 0.9, 2.5, 7.0] {
                // Closed forms: Q(x | 2, ν) = wᵃ, Q(x | 4, ν) = wᵃ (1 + a(1 − w)),
                // w = ν/(ν + m x), a = ν/2.
                let a = dfd / 2.0;
                let w2 = (-a * (2.0 * x / dfd).ln_1p()).exp();
                assert_close(sf(2.0, dfd, x), w2, 1e-12);
                let w4 = (-a * (4.0 * x / dfd).ln_1p()).exp();
                let q4 = w4 * (1.0 + a * (4.0 * x / (dfd + 4.0 * x)));
                assert_close(sf(4.0, dfd, x), q4, 1e-12);
            }
        }
        // ν = 10¹²: m·F is χ²ₘ to O(1/ν). χ²₃ and χ²₅ tails in closed form.
        for x in [0.2, 1.0, 2.6, 6.0] {
            let y: f64 = 3.0 * x;
            let chi3 = erfc((y / 2.0).sqrt()) + (2.0 * y / PI).sqrt() * (-y / 2.0).exp();
            assert_close(sf(3.0, 1e12, x), chi3, 1e-10);
            let y: f64 = 5.0 * x;
            let chi5 =
                erfc((y / 2.0).sqrt()) + (2.0 * y / PI).sqrt() * (-y / 2.0).exp() * (1.0 + y / 3.0);
            assert_close(sf(5.0, 1e12, x), chi5, 1e-10);
        }
        // Small dfd and edges unchanged.
        assert_close(sf(5.0, 10.0, 3.325834530413011), 0.05, 1e-9);
        assert_eq!(sf(3.0, 1e7, 0.0), 1.0);
        assert_eq!(sf(3.0, 1e7, f64::INFINITY), 0.0);
    }

    #[test]
    fn discrete() {
        let p = Distribution::Poisson { lambda: 3.0 };
        // scipy.stats.poisson.pmf(2, 3), poisson.cdf(2, 3)
        assert_close(p.pdf(2.0), 0.22404180765538775, 1e-14);
        assert_close(p.cdf(2.0), 0.42319008112684353, 1e-14);
        assert_close(p.cdf(2.7), 0.42319008112684353, 1e-14);
        assert_eq!(p.pdf(2.5), 0.0);
        assert_eq!(p.ln_pdf(-1.0), f64::NEG_INFINITY);
        assert_eq!(p.cdf(-0.5), 0.0);
        assert_eq!(p.quantile(0.42319008112684353), 2.0);
        assert_eq!(p.quantile(0.5), 3.0);
        assert_eq!(p.quantile(1.0), f64::INFINITY);
        // binom(10, 0.5): pmf(5) = 252/1024, cdf(5) = 638/1024, ppf(0.5) = 5
        let b = Distribution::Binomial { n: 10, p: 0.5 };
        assert_close(b.pdf(5.0), 252.0 / 1024.0, 1e-14);
        assert_close(b.cdf(5.0), 638.0 / 1024.0, 1e-14);
        assert_eq!(b.quantile(0.5), 5.0);
        assert_eq!(b.quantile(1.0), 10.0);
        assert_eq!(b.cdf(12.0), 1.0);
        assert_eq!(b.sf(12.0), 0.0);
        assert!(b.is_discrete());
        assert_eq!(b.params(), vec![("n", 10.0), ("p", 0.5)]);
    }

    #[test]
    fn invalid_parameters() {
        let bad = Distribution::Normal {
            mean: 0.0,
            sd: -1.0,
        };
        assert!(bad.validate().is_err());
        assert!(bad.pdf(0.0).is_nan());
        assert!(bad.mean().is_nan());
        assert!(Distribution::Exponential { scale: 0.0 }.validate().is_err());
        assert!(Distribution::Binomial { n: 3, p: 1.5 }.cdf(1.0).is_nan());
        assert!(
            Distribution::Normal { mean: 0.0, sd: 1.0 }
                .quantile(1.5)
                .is_nan()
        );
    }
}
