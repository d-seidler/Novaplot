//! Generalized linear models fitted by iteratively reweighted least squares (WP-703):
//! logistic, probit and complementary log-log regression (binomial), Poisson regression,
//! Gamma regression and the Gaussian model (identical to ordinary least squares).
//!
//! [`glm`] fits a [`Design`] to a response for a [`Family`] and [`Link`] and returns the
//! report R's `summary(glm(...))` shows ([`Glm`]); [`predict`] evaluates the model at new
//! design rows and [`likelihood_ratio_test`] compares two nested models.
//!
//! # Numerics
//!
//! Each IRLS step solves the weighted least-squares problem of the working response with
//! [`regress`] (double-double Householder QR in a well-conditioned basis, rank check), so a
//! Gaussian/identity model reproduces ordinary least squares exactly. The link functions are
//! clamped like R's (`logit` and `probit` saturate at `ε` and `1 − ε`, `dμ/dη ≥ ε`). A step
//! that leaves the valid region (non-finite deviance, `η = 0` for the inverse link) is
//! halved towards the previous estimate. Iteration stops when
//! `|D − D_old| / (|D| + 0.1) <` [`GlmOptions::tolerance`] or after
//! [`GlmOptions::max_iter`] steps ([`Glm::converged`] says which).
//!
//! # Conventions
//!
//! - **Binomial response:** without [`GlmOptions::trials`], `y` is a proportion in `[0, 1]`
//!   (usually 0/1). With trials, `y` is the number of successes out of `trials` (R's
//!   `cbind(successes, failures)`). Fitted values and residuals are on the proportion scale,
//!   as in R.
//! - **Skipped rows:** rows with a non-finite design value, response or offset, a NaN or zero
//!   prior weight, or zero (or NaN) trials do not take part in the fit; their residuals are NaN.
//! - **Dispersion:** 1 for binomial and Poisson (z tests with the standard normal); for
//!   Gaussian and Gamma the Pearson estimate `X² / (n − p)` with t tests on `n − p` degrees of
//!   freedom (R's `summary.glm`). Confidence intervals are Wald intervals with the same
//!   distribution.
//! - **AIC** is `−2 ℓ + 2k` with `k = p` (+1 for the dispersion of Gaussian and Gamma) and the
//!   log-likelihood of R's families: Gaussian with the ML variance `D / n`, Gamma with the
//!   dispersion `D / Σ wᵢ`, binomial including the binomial coefficients.
//! - **Perfect separation** (binomial): when the fit drives fitted probabilities of rows to 0
//!   or 1 (within [`SEPARATION_TOLERANCE`]) the MLE does not exist and [`glm`] returns
//!   [`GlmError::PerfectSeparation`] naming those rows.

use std::fmt;

use statrs::distribution::{ChiSquared, ContinuousCDF, Normal};
use statrs::function::erf::erfc;
use statrs::function::gamma::ln_gamma;

use super::{Design, Kind, RegressionError, RegressionOptions, regress};
use crate::fit::{f_sf, student_t_quantile, student_t_sf};

/// A fitted probability closer than this to 0 or 1 (with the response at that bound) counts
/// as perfect separation.
pub const SEPARATION_TOLERANCE: f64 = 1e-8;

/// Exponential family of the response distribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Normal errors, variance function 1.
    Gaussian,
    /// Binomial proportions, variance function `μ(1 − μ)`.
    Binomial,
    /// Poisson counts, variance function `μ`.
    Poisson,
    /// Gamma (constant coefficient of variation), variance function `μ²`.
    Gamma,
}

impl Family {
    /// Display name (R's family name).
    pub fn name(self) -> &'static str {
        match self {
            Family::Gaussian => "gaussian",
            Family::Binomial => "binomial",
            Family::Poisson => "poisson",
            Family::Gamma => "Gamma",
        }
    }

    /// The canonical link (default when [`GlmOptions::link`] is `None`).
    pub fn canonical_link(self) -> Link {
        match self {
            Family::Gaussian => Link::Identity,
            Family::Binomial => Link::Logit,
            Family::Poisson => Link::Log,
            Family::Gamma => Link::Inverse,
        }
    }

    /// Whether this family can be combined with `link`.
    pub fn supports(self, link: Link) -> bool {
        match self {
            Family::Gaussian => matches!(link, Link::Identity),
            Family::Binomial => matches!(link, Link::Logit | Link::Probit | Link::Cloglog),
            Family::Poisson => matches!(link, Link::Log | Link::Identity),
            Family::Gamma => matches!(link, Link::Inverse | Link::Log | Link::Identity),
        }
    }

    /// Whether the dispersion is estimated (Gaussian, Gamma) rather than fixed at 1.
    pub fn estimates_dispersion(self) -> bool {
        matches!(self, Family::Gaussian | Family::Gamma)
    }

    fn variance(self, mu: f64) -> f64 {
        match self {
            Family::Gaussian => 1.0,
            Family::Binomial => mu * (1.0 - mu),
            Family::Poisson => mu,
            Family::Gamma => mu * mu,
        }
    }

    fn valid_mu(self, mu: f64) -> bool {
        match self {
            Family::Gaussian => mu.is_finite(),
            Family::Binomial => mu > 0.0 && mu < 1.0,
            Family::Poisson | Family::Gamma => mu > 0.0 && mu.is_finite(),
        }
    }

    /// Unit deviance `d(y, μ)`; the deviance is `Σ wᵢ d(yᵢ, μᵢ)`.
    fn unit_deviance(self, y: f64, mu: f64) -> f64 {
        match self {
            Family::Gaussian => (y - mu) * (y - mu),
            Family::Binomial => 2.0 * (ylogy(y, mu) + ylogy(1.0 - y, 1.0 - mu)),
            Family::Poisson => 2.0 * (ylogy(y, mu) - (y - mu)),
            Family::Gamma => -2.0 * ((y / mu).ln() - (y - mu) / mu),
        }
    }

    /// Starting mean (R's `mustart`) for response `y` with prior weight `w`.
    fn start(self, y: f64, w: f64) -> f64 {
        match self {
            Family::Binomial => (w * y + 0.5) / (w + 1.0),
            Family::Poisson => y + 0.1,
            Family::Gaussian | Family::Gamma => y,
        }
    }
}

impl fmt::Display for Family {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Link function `η = g(μ)` between the mean and the linear predictor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// `η = μ`.
    Identity,
    /// `η = ln μ`.
    Log,
    /// `η = 1 / μ`.
    Inverse,
    /// `η = ln(μ / (1 − μ))`; coefficients are log odds ratios.
    Logit,
    /// `η = Φ⁻¹(μ)` with Φ the standard normal distribution function.
    Probit,
    /// `η = ln(−ln(1 − μ))`.
    Cloglog,
}

impl Link {
    /// Display name (R's link name).
    pub fn name(self) -> &'static str {
        match self {
            Link::Identity => "identity",
            Link::Log => "log",
            Link::Inverse => "inverse",
            Link::Logit => "logit",
            Link::Probit => "probit",
            Link::Cloglog => "cloglog",
        }
    }

    /// `g(μ)`.
    pub fn link(self, mu: f64) -> f64 {
        match self {
            Link::Identity => mu,
            Link::Log => mu.ln(),
            Link::Inverse => 1.0 / mu,
            Link::Logit => (mu / (1.0 - mu)).ln(),
            Link::Probit => Normal::standard().inverse_cdf(mu),
            Link::Cloglog => (-(-mu).ln_1p()).ln(),
        }
    }

    /// `g⁻¹(η)`, clamped to `[ε, 1 − ε]` for the binomial links and to `≥ ε` for the log link.
    pub fn inverse(self, eta: f64) -> f64 {
        let eps = f64::EPSILON;
        match self {
            Link::Identity => eta,
            Link::Log => eta.exp().max(eps),
            Link::Inverse => 1.0 / eta,
            Link::Logit => {
                let t = if eta < -LOGIT_THRESH {
                    eps
                } else if eta > LOGIT_THRESH {
                    1.0 / eps
                } else {
                    eta.exp()
                };
                t / (1.0 + t)
            }
            Link::Probit => {
                let e = eta.clamp(-PROBIT_THRESH, PROBIT_THRESH);
                0.5 * erfc(-e / std::f64::consts::SQRT_2)
            }
            Link::Cloglog => (-(-eta.exp()).exp_m1()).clamp(eps, 1.0 - eps),
        }
    }

    /// `dμ/dη` at `η` (at least ε for the binomial and log links).
    pub fn mu_eta(self, eta: f64) -> f64 {
        let eps = f64::EPSILON;
        match self {
            Link::Identity => 1.0,
            Link::Log => eta.exp().max(eps),
            Link::Inverse => -1.0 / (eta * eta),
            Link::Logit => {
                if eta.abs() > LOGIT_THRESH {
                    eps
                } else {
                    let e = eta.exp();
                    e / ((1.0 + e) * (1.0 + e))
                }
            }
            Link::Probit => {
                let d = (-0.5 * eta * eta).exp() / (2.0 * std::f64::consts::PI).sqrt();
                d.max(eps)
            }
            Link::Cloglog => {
                let e = eta.min(700.0);
                (e - e.exp()).exp().max(eps)
            }
        }
    }

    fn valid_eta(self, eta: f64) -> bool {
        match self {
            Link::Inverse => eta != 0.0 && eta.is_finite(),
            _ => eta.is_finite(),
        }
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `−ln ε`: R's saturation threshold of the logit link.
const LOGIT_THRESH: f64 = 36.04365338911715;
/// `−Φ⁻¹(ε)`: R's saturation threshold of the probit link.
const PROBIT_THRESH: f64 = 8.125890664701906;

/// Options for [`glm`].
#[derive(Clone, Debug, PartialEq)]
pub struct GlmOptions {
    /// Response distribution.
    pub family: Family,
    /// Link function; `None` means the family's canonical link.
    pub link: Option<Link>,
    /// Binomial only: number of trials per row; `y` is then the number of successes.
    pub trials: Option<Vec<f64>>,
    /// Offset added to the linear predictor (e.g. `ln(exposure)` for Poisson rates).
    pub offset: Option<Vec<f64>>,
    /// Prior weights, one per row; `None` means all 1.
    pub weights: Option<Vec<f64>>,
    /// Confidence level of the Wald intervals, e.g. 0.95.
    pub confidence: f64,
    /// Maximum number of IRLS steps.
    pub max_iter: usize,
    /// Relative deviance change at which the iteration stops.
    pub tolerance: f64,
}

impl GlmOptions {
    /// Default options for `family` with its canonical link.
    pub fn new(family: Family) -> Self {
        GlmOptions {
            family,
            link: None,
            trials: None,
            offset: None,
            weights: None,
            confidence: 0.95,
            max_iter: 50,
            tolerance: 1e-10,
        }
    }

    /// The same options with `link`.
    pub fn with_link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }
}

impl Default for GlmOptions {
    fn default() -> Self {
        GlmOptions::new(Family::Gaussian)
    }
}

/// Odds ratios `exp(b)` of a logit model with their Wald limits.
#[derive(Clone, Debug, PartialEq)]
pub struct OddsRatios {
    /// `exp(bⱼ)` per coefficient (for the intercept: the baseline odds).
    pub ratio: Vec<f64>,
    /// `exp` of the lower confidence limits.
    pub conf_low: Vec<f64>,
    /// `exp` of the upper confidence limits.
    pub conf_high: Vec<f64>,
}

/// Result of [`glm`]. Coefficients are in the order of the design columns; per-row vectors
/// have one entry per design row.
#[derive(Clone, Debug)]
pub struct Glm {
    /// Response distribution.
    pub family: Family,
    /// Link function.
    pub link: Link,
    /// Estimated coefficients.
    pub coefficients: Vec<f64>,
    /// Standard errors (scaled by the dispersion).
    pub std_errors: Vec<f64>,
    /// Wald statistics `coefficient / std_error` (z or t, see [`Glm::t_based`]).
    pub statistics: Vec<f64>,
    /// Two-sided p-values of the Wald statistics.
    pub p_values: Vec<f64>,
    /// Lower Wald confidence limits.
    pub conf_low: Vec<f64>,
    /// Upper Wald confidence limits.
    pub conf_high: Vec<f64>,
    /// Coefficient covariance `φ (XᵀWX)⁻¹`, `p × p` row-major.
    pub covariance: Vec<f64>,
    /// Whether the statistics are t (estimated dispersion, `df_residual` degrees of freedom)
    /// rather than standard normal z.
    pub t_based: bool,
    /// Odds ratios for the logit link, `None` otherwise.
    pub odds_ratios: Option<OddsRatios>,
    /// Dispersion φ: 1, or the Pearson estimate for Gaussian and Gamma.
    pub dispersion: f64,
    /// Residual deviance `Σ wᵢ d(yᵢ, μᵢ)`.
    pub deviance: f64,
    /// Deviance of the intercept-only model (with the offset), or of `μ = g⁻¹(offset)` without
    /// an intercept.
    pub null_deviance: f64,
    /// Residual degrees of freedom `n_used − p`.
    pub df_residual: usize,
    /// Null degrees of freedom `n_used − 1` (with intercept) or `n_used`.
    pub df_null: usize,
    /// Maximised log-likelihood (see the module conventions).
    pub log_likelihood: f64,
    /// Akaike information criterion `−2ℓ + 2k`.
    pub aic: f64,
    /// Bayesian information criterion `−2ℓ + k ln n_used`.
    pub bic: f64,
    /// Pearson's `X² = Σ wᵢ (yᵢ − μᵢ)² / V(μᵢ)`.
    pub pearson_chi2: f64,
    /// Fitted means μ (proportions for binomial); NaN where the row or offset is not finite.
    pub fitted: Vec<f64>,
    /// Linear predictor η including the offset; NaN where the row or offset is not finite.
    pub linear_predictor: Vec<f64>,
    /// Response residuals `y − μ` (NaN for skipped rows).
    pub residuals_response: Vec<f64>,
    /// Pearson residuals `(y − μ) √w / √V(μ)` (NaN for skipped rows).
    pub residuals_pearson: Vec<f64>,
    /// Deviance residuals `sign(y − μ) √(w d(y, μ))` (NaN for skipped rows).
    pub residuals_deviance: Vec<f64>,
    /// Number of rows used.
    pub n_used: usize,
    /// IRLS steps taken.
    pub iterations: usize,
    /// Whether the deviance criterion was met within [`GlmOptions::max_iter`].
    pub converged: bool,
    /// Confidence level of the intervals.
    pub confidence: f64,
}

impl Glm {
    /// Two-sided critical value of the Wald statistic at `level`.
    fn critical(&self, level: f64) -> f64 {
        critical(self.t_based, self.df_residual, level)
    }
}

/// Why [`glm`] or [`likelihood_ratio_test`] failed.
#[derive(Clone, Debug, PartialEq)]
pub enum GlmError {
    /// A weighted least-squares step failed (lengths, weights, rank, ...).
    Regression(RegressionError),
    /// The link cannot be used with the family.
    UnsupportedLink {
        /// The family.
        family: Family,
        /// The link.
        link: Link,
    },
    /// A response value outside the family's support.
    InvalidResponse {
        /// Row index.
        index: usize,
        /// The value.
        value: f64,
    },
    /// A negative or infinite number of trials, or trials given for a non-binomial family.
    InvalidTrials {
        /// Row index.
        index: usize,
        /// The value.
        value: f64,
    },
    /// Fitted probabilities reached 0 or 1: the maximum-likelihood estimate does not exist.
    PerfectSeparation {
        /// Rows fitted at 0 or 1.
        rows: Vec<usize>,
    },
    /// No valid step could be found (step halving failed).
    Diverged,
    /// The models given to [`likelihood_ratio_test`] are not nested fits of the same data.
    NotNested(&'static str),
}

impl fmt::Display for GlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GlmError::Regression(e) => e.fmt(f),
            GlmError::UnsupportedLink { family, link } => {
                write!(f, "the {link} link cannot be used with the {family} family")
            }
            GlmError::InvalidResponse { index, value } => {
                write!(f, "response {value} in row {} is not allowed", index + 1)
            }
            GlmError::InvalidTrials { index, value } => {
                write!(
                    f,
                    "number of trials {value} in row {} is not allowed",
                    index + 1
                )
            }
            GlmError::PerfectSeparation { rows } => write!(
                f,
                "perfect separation: fitted probabilities of {} rows are 0 or 1, the estimates do not exist",
                rows.len()
            ),
            GlmError::Diverged => write!(f, "the iteration diverged"),
            GlmError::NotNested(why) => write!(f, "the models are not nested: {why}"),
        }
    }
}

impl std::error::Error for GlmError {}

impl From<RegressionError> for GlmError {
    fn from(e: RegressionError) -> Self {
        GlmError::Regression(e)
    }
}

/// The data of one IRLS problem, per design row.
struct Problem<'a> {
    design: &'a Design,
    family: Family,
    link: Link,
    /// Response on the mean scale (proportion for binomial).
    y: Vec<f64>,
    /// Prior weight × trials.
    w: Vec<f64>,
    /// Prior weight alone.
    prior: Vec<f64>,
    /// Trials (1 when not binomial or not given).
    trials: Vec<f64>,
    /// Offset (0 when none, NaN when not finite).
    offset: Vec<f64>,
    used: Vec<bool>,
}

struct IrlsFit {
    beta: Vec<f64>,
    cov_unscaled: Vec<f64>,
    eta: Vec<f64>,
    mu: Vec<f64>,
    deviance: f64,
    iterations: usize,
    converged: bool,
}

impl Problem<'_> {
    fn row_finite(&self, i: usize) -> bool {
        let d = self.design;
        if let Kind::Polynomial { x, .. } = &d.kind
            && !x[i].is_finite()
        {
            return false;
        }
        (0..d.p).all(|j| d.value(i, j).is_finite()) && self.offset[i].is_finite()
    }

    /// η and μ for every row at `beta` (NaN where the row is not finite).
    fn evaluate(&self, beta: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let n = self.design.n;
        let mut eta = vec![f64::NAN; n];
        let mut mu = vec![f64::NAN; n];
        for i in 0..n {
            if !self.row_finite(i) {
                continue;
            }
            let lin: f64 = beta
                .iter()
                .enumerate()
                .map(|(j, b)| self.design.value(i, j) * b)
                .sum();
            eta[i] = lin + self.offset[i];
            mu[i] = self.link.inverse(eta[i]);
        }
        (eta, mu)
    }

    fn deviance(&self, mu: &[f64]) -> f64 {
        (0..self.y.len())
            .filter(|&i| self.used[i])
            .map(|i| self.w[i] * self.family.unit_deviance(self.y[i], mu[i]))
            .sum()
    }

    fn valid(&self, eta: &[f64], mu: &[f64]) -> bool {
        (0..self.y.len())
            .filter(|&i| self.used[i])
            .all(|i| self.link.valid_eta(eta[i]) && self.family.valid_mu(mu[i]))
    }

    /// Used rows fitted at 0 or 1 with the response at that bound (binomial only).
    fn boundary_rows(&self, mu: &[f64]) -> Vec<usize> {
        if self.family != Family::Binomial {
            return Vec::new();
        }
        (0..self.y.len())
            .filter(|&i| {
                self.used[i]
                    && ((mu[i] < SEPARATION_TOLERANCE && self.y[i] == 0.0)
                        || (mu[i] > 1.0 - SEPARATION_TOLERANCE && self.y[i] == 1.0))
            })
            .collect()
    }

    /// One weighted least-squares step: regresses the working response at (η, μ) with the
    /// working weights; the covariance of the result is the unscaled `(XᵀWX)⁻¹`.
    fn step(&self, eta: &[f64], mu: &[f64]) -> Result<super::Regression, RegressionError> {
        let n = self.design.n;
        let mut z = vec![f64::NAN; n];
        let mut wt = vec![f64::NAN; n];
        for i in (0..n).filter(|&i| self.used[i]) {
            let d = self.link.mu_eta(eta[i]);
            z[i] = eta[i] - self.offset[i] + (self.y[i] - mu[i]) / d;
            wt[i] = self.w[i] * d * d / self.family.variance(mu[i]);
        }
        let opts = RegressionOptions {
            weights: Some(wt),
            confidence: 0.95,
            scale_errors: false,
        };
        regress(self.design, &z, &opts)
    }

    fn irls(&self, max_iter: usize, tol: f64) -> Result<IrlsFit, GlmError> {
        let n = self.design.n;
        let mut eta = vec![f64::NAN; n];
        let mut mu = vec![f64::NAN; n];
        for i in 0..n {
            if self.used[i] {
                mu[i] = self.family.start(self.y[i], self.w[i]);
                eta[i] = self.link.link(mu[i]);
            }
        }
        if !self.valid(&eta, &mu) {
            return Err(GlmError::Diverged);
        }
        let mut dev = self.deviance(&mu);
        let mut beta_old: Option<Vec<f64>> = None;
        let mut cov = Vec::new();
        let mut converged = false;
        let mut iterations = 0;
        while iterations < max_iter {
            iterations += 1;
            let reg = match self.step(&eta, &mu) {
                Ok(r) => r,
                Err(e) => {
                    let rows = self.boundary_rows(&mu);
                    if beta_old.is_some() && !rows.is_empty() {
                        return Err(GlmError::PerfectSeparation { rows });
                    }
                    return Err(e.into());
                }
            };
            let mut beta = reg.coefficients;
            let mut halvings = 0;
            let dev_new = loop {
                let (e, m) = self.evaluate(&beta);
                if self.valid(&e, &m) {
                    let d = self.deviance(&m);
                    if d.is_finite() {
                        eta = e;
                        mu = m;
                        break d;
                    }
                }
                let Some(old) = &beta_old else {
                    return Err(GlmError::Diverged);
                };
                if halvings == 30 {
                    return Err(GlmError::Diverged);
                }
                halvings += 1;
                for (b, o) in beta.iter_mut().zip(old) {
                    *b = 0.5 * (*b + o);
                }
            };
            cov = reg.covariance;
            let change = (dev_new - dev).abs() / (dev_new.abs() + 0.1);
            dev = dev_new;
            beta_old = Some(beta);
            if change < tol {
                converged = true;
                break;
            }
        }
        let mut beta = beta_old.ok_or(GlmError::Diverged)?;
        // The deviance criterion lags one step behind: one more step polishes the estimate
        // (quadratic convergence) and gives the covariance at the final weights.
        if converged && let Ok(reg) = self.step(&eta, &mu) {
            let (e, m) = self.evaluate(&reg.coefficients);
            if self.valid(&e, &m) {
                let d = self.deviance(&m);
                if d.is_finite() {
                    (beta, eta, mu, dev, cov) = (reg.coefficients, e, m, d, reg.covariance);
                }
            }
        }
        Ok(IrlsFit {
            beta,
            cov_unscaled: cov,
            eta,
            mu,
            deviance: dev,
            iterations,
            converged,
        })
    }
}

/// Fits the generalized linear model `g(E[y]) = X b + offset` by IRLS.
///
/// See the module documentation for the response conventions, numerics and statistics.
pub fn glm(design: &Design, y: &[f64], opts: &GlmOptions) -> Result<Glm, GlmError> {
    let (n, p) = (design.n, design.p);
    let family = opts.family;
    let link = opts.link.unwrap_or(family.canonical_link());
    if !family.supports(link) {
        return Err(GlmError::UnsupportedLink { family, link });
    }
    if p == 0 {
        return Err(RegressionError::EmptyModel.into());
    }
    super::check_len("y", n, y.len())?;
    for (what, v) in [
        ("weights", &opts.weights),
        ("trials", &opts.trials),
        ("offset", &opts.offset),
    ] {
        if let Some(v) = v {
            super::check_len(what, n, v.len())?;
        }
    }
    if !(opts.confidence > 0.0 && opts.confidence < 1.0) {
        return Err(RegressionError::InvalidConfidence(opts.confidence).into());
    }
    if family != Family::Binomial
        && let Some(t) = &opts.trials
    {
        return Err(GlmError::InvalidTrials {
            index: 0,
            value: t.first().copied().unwrap_or(f64::NAN),
        });
    }

    let mut pr = Problem {
        design,
        family,
        link,
        y: vec![f64::NAN; n],
        w: vec![0.0; n],
        prior: vec![0.0; n],
        trials: vec![1.0; n],
        offset: opts.offset.clone().unwrap_or_else(|| vec![0.0; n]),
        used: vec![false; n],
    };
    for i in 0..n {
        let w = opts.weights.as_ref().map_or(1.0, |w| w[i]);
        if w.is_nan() {
            continue;
        }
        if w < 0.0 || w.is_infinite() {
            return Err(RegressionError::InvalidWeight { index: i, value: w }.into());
        }
        let m = opts.trials.as_ref().map_or(1.0, |t| t[i]);
        if m.is_nan() {
            continue;
        }
        if m < 0.0 || m.is_infinite() {
            return Err(GlmError::InvalidTrials { index: i, value: m });
        }
        if w == 0.0 || m == 0.0 || !y[i].is_finite() || !pr.row_finite(i) {
            continue;
        }
        let ok = match family {
            Family::Gaussian => true,
            Family::Binomial => y[i] >= 0.0 && y[i] <= m,
            Family::Poisson => y[i] >= 0.0,
            Family::Gamma => y[i] > 0.0,
        };
        if !ok {
            return Err(GlmError::InvalidResponse {
                index: i,
                value: y[i],
            });
        }
        pr.used[i] = true;
        pr.y[i] = y[i] / m;
        pr.prior[i] = w;
        pr.trials[i] = m;
        pr.w[i] = w * m;
    }

    let fit = pr.irls(opts.max_iter, opts.tolerance)?;
    let rows = pr.boundary_rows(&fit.mu);
    if !rows.is_empty() {
        return Err(GlmError::PerfectSeparation { rows });
    }

    let n_used = pr.used.iter().filter(|u| **u).count();
    let df_residual = n_used - p;
    let mut residuals_response = vec![f64::NAN; n];
    let mut residuals_pearson = vec![f64::NAN; n];
    let mut residuals_deviance = vec![f64::NAN; n];
    let mut pearson_chi2 = 0.0;
    for i in (0..n).filter(|&i| pr.used[i]) {
        let (yi, mi, wi) = (pr.y[i], fit.mu[i], pr.w[i]);
        let r = yi - mi;
        let pe = r * (wi / family.variance(mi)).sqrt();
        residuals_response[i] = r;
        residuals_pearson[i] = pe;
        residuals_deviance[i] = r.signum() * (wi * family.unit_deviance(yi, mi)).max(0.0).sqrt();
        if r == 0.0 {
            residuals_deviance[i] = 0.0;
        }
        pearson_chi2 += pe * pe;
    }
    let dispersion = if !family.estimates_dispersion() {
        1.0
    } else if df_residual > 0 {
        pearson_chi2 / df_residual as f64
    } else {
        f64::NAN
    };

    let t_based = family.estimates_dispersion();
    let covariance: Vec<f64> = fit.cov_unscaled.iter().map(|c| c * dispersion).collect();
    let coefficients = fit.beta;
    let std_errors: Vec<f64> = (0..p).map(|j| covariance[j * p + j].sqrt()).collect();
    let statistics: Vec<f64> = (0..p).map(|j| coefficients[j] / std_errors[j]).collect();
    let p_values = statistics
        .iter()
        .map(|s| two_sided_p(*s, t_based, df_residual))
        .collect();
    let q = critical(t_based, df_residual, opts.confidence);
    let conf_low: Vec<f64> = (0..p)
        .map(|j| coefficients[j] - q * std_errors[j])
        .collect();
    let conf_high: Vec<f64> = (0..p)
        .map(|j| coefficients[j] + q * std_errors[j])
        .collect();
    let odds_ratios = (link == Link::Logit).then(|| OddsRatios {
        ratio: coefficients.iter().map(|b| b.exp()).collect(),
        conf_low: conf_low.iter().map(|b| b.exp()).collect(),
        conf_high: conf_high.iter().map(|b| b.exp()).collect(),
    });

    // Null model: intercept only (with the offset), or μ = g⁻¹(offset).
    let null_deviance = if design.intercept {
        let ones = Design {
            n,
            p: 1,
            data: vec![1.0; n],
            intercept: true,
            kind: Kind::Multiple,
        };
        let null = Problem {
            design: &ones,
            family,
            link,
            y: pr.y.clone(),
            w: pr.w.clone(),
            prior: pr.prior.clone(),
            trials: pr.trials.clone(),
            offset: pr.offset.clone(),
            used: pr.used.clone(),
        };
        null.irls(opts.max_iter, opts.tolerance)
            .map_or(f64::NAN, |f| f.deviance)
    } else {
        let mu: Vec<f64> = pr.offset.iter().map(|o| link.inverse(*o)).collect();
        pr.deviance(&mu)
    };
    let df_null = n_used - usize::from(design.intercept);

    let log_likelihood = log_likelihood(&pr, &fit.mu, fit.deviance);
    let k = (p + usize::from(family.estimates_dispersion())) as f64;
    let aic = -2.0 * log_likelihood + 2.0 * k;
    let bic = -2.0 * log_likelihood + k * (n_used as f64).ln();

    Ok(Glm {
        family,
        link,
        coefficients,
        std_errors,
        statistics,
        p_values,
        conf_low,
        conf_high,
        covariance,
        t_based,
        odds_ratios,
        dispersion,
        deviance: fit.deviance,
        null_deviance,
        df_residual,
        df_null,
        log_likelihood,
        aic,
        bic,
        pearson_chi2,
        fitted: fit.mu,
        linear_predictor: fit.eta,
        residuals_response,
        residuals_pearson,
        residuals_deviance,
        n_used,
        iterations: fit.iterations,
        converged: fit.converged,
        confidence: opts.confidence,
    })
}

/// Log-likelihood of the fitted model (R's family `aic` functions).
fn log_likelihood(pr: &Problem, mu: &[f64], deviance: f64) -> f64 {
    let rows = (0..pr.y.len()).filter(|&i| pr.used[i]);
    match pr.family {
        Family::Gaussian => {
            let n = rows.clone().count() as f64;
            let sum_ln_w: f64 = rows.map(|i| pr.w[i].ln()).sum();
            let var = deviance / n;
            -0.5 * (n * ((2.0 * std::f64::consts::PI * var).ln() + 1.0) - sum_ln_w)
        }
        Family::Binomial => rows
            .map(|i| {
                let m = pr.trials[i];
                let k = pr.y[i] * m;
                let ln_choose = ln_gamma(m + 1.0) - ln_gamma(k + 1.0) - ln_gamma(m - k + 1.0);
                pr.prior[i] * (ln_choose + xlogy(k, mu[i]) + xlogy(m - k, 1.0 - mu[i]))
            })
            .sum(),
        Family::Poisson => rows
            .map(|i| {
                let y = pr.y[i];
                pr.w[i] * (xlogy(y, mu[i]) - mu[i] - ln_gamma(y + 1.0))
            })
            .sum(),
        Family::Gamma => {
            let sum_w: f64 = rows.clone().map(|i| pr.w[i]).sum();
            let shape = sum_w / deviance;
            rows.map(|i| {
                let (y, scale) = (pr.y[i], mu[i] / shape);
                pr.w[i]
                    * ((shape - 1.0) * y.ln() - y / scale - ln_gamma(shape) - shape * scale.ln())
            })
            .sum()
        }
    }
}

/// Predictions of a fitted model at new design rows.
#[derive(Clone, Debug, PartialEq)]
pub struct GlmPrediction {
    /// Linear predictor η (including the offset).
    pub link: Vec<f64>,
    /// Mean `μ = g⁻¹(η)`.
    pub response: Vec<f64>,
    /// Standard error of η, `√(gᵀ C g)`.
    pub se_link: Vec<f64>,
    /// Lower Wald limit of μ at [`Glm::confidence`] (transformed from the η interval).
    pub conf_low: Vec<f64>,
    /// Upper Wald limit of μ at [`Glm::confidence`].
    pub conf_high: Vec<f64>,
}

/// Evaluates `fit` at the rows of `rows` (same columns as the fitted design) with an optional
/// offset per row. Rows that are not finite, or a design with a different number of columns,
/// give NaN.
pub fn predict(fit: &Glm, rows: &Design, offset: Option<&[f64]>) -> GlmPrediction {
    let n = rows.n;
    let p = fit.coefficients.len();
    let mut out = GlmPrediction {
        link: vec![f64::NAN; n],
        response: vec![f64::NAN; n],
        se_link: vec![f64::NAN; n],
        conf_low: vec![f64::NAN; n],
        conf_high: vec![f64::NAN; n],
    };
    if rows.p != p {
        return out;
    }
    let q = fit.critical(fit.confidence);
    for i in 0..n {
        let off = offset.map_or(0.0, |o| o.get(i).copied().unwrap_or(f64::NAN));
        let g: Vec<f64> = (0..p).map(|j| rows.value(i, j)).collect();
        if !off.is_finite() || g.iter().any(|v| !v.is_finite()) {
            continue;
        }
        let eta = g
            .iter()
            .zip(&fit.coefficients)
            .map(|(a, b)| a * b)
            .sum::<f64>()
            + off;
        let mut var = 0.0;
        for a in 0..p {
            for b in 0..p {
                var += g[a] * fit.covariance[a * p + b] * g[b];
            }
        }
        let se = var.max(0.0).sqrt();
        let (lo, hi) = (
            fit.link.inverse(eta - q * se),
            fit.link.inverse(eta + q * se),
        );
        out.link[i] = eta;
        out.response[i] = fit.link.inverse(eta);
        out.se_link[i] = se;
        out.conf_low[i] = lo.min(hi);
        out.conf_high[i] = lo.max(hi);
    }
    out
}

/// Likelihood-ratio (analysis of deviance) test of a reduced model against a full model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LrTest {
    /// Deviance difference `D_reduced − D_full`.
    pub deviance_change: f64,
    /// Difference of the numbers of coefficients.
    pub df: usize,
    /// χ² statistic: the deviance change, divided by the full model's dispersion when it is
    /// estimated (R's `anova(..., test = "Chisq")`).
    pub statistic: f64,
    /// Upper χ²(df) tail probability of [`statistic`](Self::statistic).
    pub p_value: f64,
    /// F statistic `(ΔD / df) / φ_full` for families with estimated dispersion, NaN otherwise.
    pub f_value: f64,
    /// Upper F(df, df_residual of the full model) tail probability of the F statistic.
    pub f_p_value: f64,
}

/// Tests whether `full` fits significantly better than the nested `reduced` model (both fitted
/// to the same rows with the same family and link). Nesting of the column spaces is the
/// caller's responsibility; only the family, link, rows and parameter counts are checked.
pub fn likelihood_ratio_test(reduced: &Glm, full: &Glm) -> Result<LrTest, GlmError> {
    if reduced.family != full.family || reduced.link != full.link {
        return Err(GlmError::NotNested("family or link differ"));
    }
    if reduced.n_used != full.n_used {
        return Err(GlmError::NotNested("different numbers of rows"));
    }
    let (pr, pf) = (reduced.coefficients.len(), full.coefficients.len());
    if pr >= pf {
        return Err(GlmError::NotNested(
            "the reduced model must have fewer coefficients",
        ));
    }
    let df = pf - pr;
    let change = reduced.deviance - full.deviance;
    let (statistic, f_value, f_p_value) = if full.family.estimates_dispersion() {
        let f = change / df as f64 / full.dispersion;
        let fp = if f.is_finite() && full.df_residual > 0 {
            f_sf(f.max(0.0), df as f64, full.df_residual as f64)
        } else {
            f64::NAN
        };
        (change / full.dispersion, f, fp)
    } else {
        (change, f64::NAN, f64::NAN)
    };
    let p_value = ChiSquared::new(df as f64).map_or(f64::NAN, |d| d.sf(statistic.max(0.0)));
    Ok(LrTest {
        deviance_change: change,
        df,
        statistic,
        p_value,
        f_value,
        f_p_value,
    })
}

/// `y ln(y / μ)` with `0 ln 0 = 0`.
fn ylogy(y: f64, mu: f64) -> f64 {
    if y == 0.0 { 0.0 } else { y * (y / mu).ln() }
}

/// `x ln y` with `0 ln y = 0`.
fn xlogy(x: f64, y: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x * y.ln() }
}

fn critical(t_based: bool, df: usize, level: f64) -> f64 {
    if !t_based {
        Normal::standard().inverse_cdf(0.5 + level / 2.0)
    } else if df > 0 {
        student_t_quantile(0.5 + level / 2.0, df as f64)
    } else {
        f64::NAN
    }
}

fn two_sided_p(stat: f64, t_based: bool, df: usize) -> f64 {
    if stat.is_nan() {
        f64::NAN
    } else if stat.is_infinite() {
        0.0
    } else if !t_based {
        erfc(stat.abs() / std::f64::consts::SQRT_2)
    } else if df > 0 {
        2.0 * student_t_sf(stat.abs(), df as f64)
    } else {
        f64::NAN
    }
}
