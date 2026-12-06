//! Autocorrelation, partial autocorrelation, portmanteau tests and differencing.

use super::util::qnorm;
use super::{check_finite, check_level};
use crate::stats::{Distribution, StatsError, TestResult};

/// Options of [`acf`] and [`pacf`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AcfOptions {
    /// Largest lag. Default (`None`) as R: `⌊10 log₁₀ n⌋`, at most `n − 1`.
    pub max_lag: Option<usize>,
    /// Confidence level of the bands, default 0.95 (z = 1.96).
    pub level: f64,
}

impl Default for AcfOptions {
    fn default() -> Self {
        Self {
            max_lag: None,
            level: 0.95,
        }
    }
}

/// Sample autocorrelation function, as returned by [`acf`].
#[derive(Clone, Debug, PartialEq)]
pub struct Acf {
    /// Autocovariances `c(k) = Σₜ (xₜ − x̄)(xₜ₊ₖ − x̄) / n` for lags `0..=max_lag`.
    pub acov: Vec<f64>,
    /// Autocorrelations `r(k) = c(k) / c(0)` for lags `0..=max_lag` (`r(0) = 1`).
    pub acf: Vec<f64>,
    /// Number of observations.
    pub n: usize,
    /// Half-width of the white-noise band, `z / √n` (z = 1.96 at 95 %).
    pub band: f64,
    /// Bartlett (MA) band half-width per lag `0..=max_lag`:
    /// `z √((1 + 2 Σ_{j<k} r(j)²) / n)` (NaN at lag 0).
    pub bartlett_band: Vec<f64>,
}

/// Sample partial autocorrelation function, as returned by [`pacf`].
#[derive(Clone, Debug, PartialEq)]
pub struct Pacf {
    /// Partial autocorrelations for lags `1..=max_lag` (`pacf[0]` is lag 1).
    pub pacf: Vec<f64>,
    /// Number of observations.
    pub n: usize,
    /// Half-width of the white-noise band, `z / √n`.
    pub band: f64,
}

fn default_lag(n: usize, max_lag: Option<usize>) -> usize {
    let lag = max_lag.unwrap_or_else(|| (10.0 * (n as f64).log10()).floor() as usize);
    lag.min(n - 1)
}

/// Biased autocovariances `c(0..=max_lag)` of `x` about its mean.
pub(crate) fn autocov(x: &[f64], max_lag: usize) -> Vec<f64> {
    let n = x.len();
    let mean = x.iter().sum::<f64>() / n as f64;
    let d: Vec<f64> = x.iter().map(|v| v - mean).collect();
    (0..=max_lag)
        .map(|k| (0..n - k).map(|t| d[t] * d[t + k]).sum::<f64>() / n as f64)
        .collect()
}

/// Sample autocorrelation of `x` with the biased estimator (divisor `n`) as R `acf`.
pub fn acf(x: &[f64], opts: &AcfOptions) -> Result<Acf, StatsError> {
    check_finite(x, 2)?;
    check_level(opts.level)?;
    let n = x.len();
    let max_lag = default_lag(n, opts.max_lag);
    let acov = autocov(x, max_lag);
    if acov[0] == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let acf: Vec<f64> = acov.iter().map(|c| c / acov[0]).collect();
    let z = qnorm(0.5 + opts.level / 2.0);
    let nf = n as f64;
    let mut sum = 1.0;
    let mut bartlett_band = vec![f64::NAN];
    for k in 1..=max_lag {
        if k > 1 {
            sum += 2.0 * acf[k - 1] * acf[k - 1];
        }
        bartlett_band.push(z * (sum / nf).sqrt());
    }
    Ok(Acf {
        acov,
        acf,
        n,
        band: z / nf.sqrt(),
        bartlett_band,
    })
}

/// Partial autocorrelations `φₖₖ` from autocorrelations `r(0..=m)` by the Durbin–Levinson
/// recursion; returns lags `1..=m`.
pub(crate) fn durbin_levinson(r: &[f64]) -> Vec<f64> {
    let m = r.len() - 1;
    let mut out = Vec::with_capacity(m);
    let mut phi: Vec<f64> = Vec::new();
    for k in 1..=m {
        let num = r[k] - (1..k).map(|j| phi[j - 1] * r[k - j]).sum::<f64>();
        let den = 1.0 - (1..k).map(|j| phi[j - 1] * r[j]).sum::<f64>();
        let pkk = num / den;
        let prev = phi.clone();
        for j in 1..k {
            phi[j - 1] = prev[j - 1] - pkk * prev[k - j - 1];
        }
        phi.push(pkk);
        out.push(pkk);
    }
    out
}

/// Sample partial autocorrelation of `x` (Durbin–Levinson on the biased ACF, as R `pacf`).
pub fn pacf(x: &[f64], opts: &AcfOptions) -> Result<Pacf, StatsError> {
    let a = acf(x, opts)?;
    Ok(Pacf {
        pacf: durbin_levinson(&a.acf),
        n: a.n,
        band: a.band,
    })
}

/// Which portmanteau statistic [`box_test`] computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxTestKind {
    /// Box–Pierce: `Q = n Σₖ r(k)²`.
    BoxPierce,
    /// Ljung–Box: `Q = n (n + 2) Σₖ r(k)² / (n − k)`.
    LjungBox,
}

/// Result of [`box_test`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxTest {
    /// Statistic `Q`, p-value from χ² with `df` degrees of freedom.
    pub result: TestResult,
    /// Number of lags summed.
    pub lag: usize,
    /// Degrees of freedom `lag − fitdf`.
    pub df: usize,
}

/// Box–Pierce or Ljung–Box test of no autocorrelation up to `lag` (R `Box.test`). For
/// residuals of an ARMA(p, q) model pass `fitdf = p + q`.
pub fn box_test(
    x: &[f64],
    lag: usize,
    fitdf: usize,
    kind: BoxTestKind,
    alpha: f64,
) -> Result<BoxTest, StatsError> {
    check_finite(x, 2)?;
    crate::stats::check_alpha(alpha)?;
    let n = x.len();
    if lag == 0 || lag >= n || fitdf >= lag {
        return Err(StatsError::InvalidParameter(format!(
            "need 0 ≤ fitdf < lag < n, got lag {lag}, fitdf {fitdf}, n {n}"
        )));
    }
    let c = autocov(x, lag);
    if c[0] == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let nf = n as f64;
    let q = match kind {
        BoxTestKind::BoxPierce => nf * (1..=lag).map(|k| (c[k] / c[0]).powi(2)).sum::<f64>(),
        BoxTestKind::LjungBox => {
            nf * (nf + 2.0)
                * (1..=lag)
                    .map(|k| (c[k] / c[0]).powi(2) / (nf - k as f64))
                    .sum::<f64>()
        }
    };
    let df = lag - fitdf;
    let p = Distribution::ChiSquared { df: df as f64 }.sf(q);
    Ok(BoxTest {
        result: TestResult::new(q, p, alpha),
        lag,
        df,
    })
}

/// Lagged differences of order `differences` (R `diff(x, lag, differences)`): each pass
/// replaces `x` by `x[t] − x[t − lag]`, shortening it by `lag`. Empty if `x` is too short.
pub fn diff(x: &[f64], lag: usize, differences: usize) -> Vec<f64> {
    let mut v = x.to_vec();
    for _ in 0..differences {
        if v.len() <= lag {
            return Vec::new();
        }
        v = (lag..v.len()).map(|t| v[t] - v[t - lag]).collect();
    }
    v
}

/// Seasonal differences `(1 − Bˢ)ᴰ x` of period `period` (same as [`diff`] with
/// `lag = period`).
pub fn seasonal_diff(x: &[f64], period: usize, differences: usize) -> Vec<f64> {
    diff(x, period, differences)
}
