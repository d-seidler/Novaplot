//! Exponential smoothing: simple, Holt (additive trend, optionally damped) and
//! Holt–Winters with additive or multiplicative seasonality, following R `HoltWinters`.
//!
//! With level `l`, trend `b`, seasonal `s` (period f) and damping φ (1 = undamped), the
//! one-step prediction of `xₜ` is `x̂ₜ = lₜ₋₁ + φ bₜ₋₁ (+ sₜ₋f, or · sₜ₋f)` and the updates are
//!
//! - `lₜ = α (xₜ − sₜ₋f) + (1 − α)(lₜ₋₁ + φ bₜ₋₁)` (`xₜ / sₜ₋f` for multiplicative),
//! - `bₜ = β (lₜ − lₜ₋₁) + (1 − β) φ bₜ₋₁`,
//! - `sₜ = γ (xₜ − lₜ) + (1 − γ) sₜ₋f` (`xₜ / lₜ`).
//!
//! Start values as R: simple smoothing starts with `l = x₁` and predicts from `x₂`; Holt
//! with `l = x₂`, `b = x₂ − x₁` and predicts from `x₃`; seasonal models decompose the first
//! two periods ([`decompose`](super::decompose)), take `l`, `b` from a straight line through
//! that trend and `s` from its seasonal figure, and predict from `x_{f+1}`. Parameters not
//! given are chosen to minimise the sum of squared one-step errors (start α = 0.3,
//! β = 0.1, γ = 0.1, φ = 0.9; all in (0, 1)).

use super::decompose::{DecomposeKind, decompose};
use super::util::{minimize, ols, qnorm};
use super::{Forecast, check_finite, check_level};
use crate::stats::StatsError;

/// Seasonal model of [`holt_winters`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeasonalType {
    /// `x̂ = l + b + s`.
    Additive,
    /// `x̂ = (l + b) · s`.
    Multiplicative,
}

/// Options of [`holt_winters`]. Parameters set to `None` are estimated.
#[derive(Clone, Debug, PartialEq)]
pub struct HoltWintersOptions {
    /// Whether the model has a trend.
    pub trend: bool,
    /// Whether the trend is damped by φ.
    pub damped: bool,
    /// Seasonal model, if any.
    pub seasonal: Option<SeasonalType>,
    /// Seasonal period (used only with `seasonal`).
    pub period: usize,
    /// Level smoothing α.
    pub alpha: Option<f64>,
    /// Trend smoothing β.
    pub beta: Option<f64>,
    /// Seasonal smoothing γ.
    pub gamma: Option<f64>,
    /// Damping φ (only with `damped`).
    pub phi: Option<f64>,
}

impl HoltWintersOptions {
    /// Simple exponential smoothing (level only).
    pub fn simple() -> Self {
        Self {
            trend: false,
            damped: false,
            seasonal: None,
            period: 1,
            alpha: None,
            beta: None,
            gamma: None,
            phi: None,
        }
    }

    /// Holt's linear trend method.
    pub fn holt() -> Self {
        Self {
            trend: true,
            ..Self::simple()
        }
    }

    /// Holt–Winters with trend and the given seasonality.
    pub fn seasonal(kind: SeasonalType, period: usize) -> Self {
        Self {
            trend: true,
            seasonal: Some(kind),
            period,
            ..Self::simple()
        }
    }
}

/// A fitted exponential smoothing model, as returned by [`holt_winters`].
#[derive(Clone, Debug, PartialEq)]
pub struct HoltWinters {
    /// Level smoothing α.
    pub alpha: f64,
    /// Trend smoothing β (NaN without trend).
    pub beta: f64,
    /// Seasonal smoothing γ (NaN without seasonality).
    pub gamma: f64,
    /// Damping φ (1 unless damped).
    pub phi: f64,
    /// Index of the first predicted value.
    pub start: usize,
    /// Start level `l₀`.
    pub level0: f64,
    /// Start trend `b₀` (0 without trend).
    pub trend0: f64,
    /// Start seasonal values for the period before `start` (empty without seasonality).
    pub season0: Vec<f64>,
    /// One-step predictions aligned with the input (NaN before `start`).
    pub fitted: Vec<f64>,
    /// Level after each update, aligned with the input (NaN before `start`).
    pub level: Vec<f64>,
    /// Trend after each update (NaN before `start`).
    pub trend: Vec<f64>,
    /// Seasonal value after each update (NaN before `start`).
    pub season: Vec<f64>,
    /// Sum of squared one-step errors.
    pub sse: f64,
    has_trend: bool,
    seasonal: Option<SeasonalType>,
    period: usize,
    residuals: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Params {
    alpha: f64,
    beta: f64,
    gamma: f64,
    phi: f64,
}

struct Start {
    start: usize,
    l0: f64,
    b0: f64,
    s0: Vec<f64>,
}

struct Run {
    sse: f64,
    fitted: Vec<f64>,
    level: Vec<f64>,
    trend: Vec<f64>,
    season: Vec<f64>,
}

/// The smoothing recursion (R's `C_HoltWinters`, with damping).
fn run(x: &[f64], st: &Start, p: Params, opts: &HoltWintersOptions) -> Run {
    let n = x.len();
    let mult = opts.seasonal == Some(SeasonalType::Multiplicative);
    let phi = if opts.damped { p.phi } else { 1.0 };
    let (mut l, mut b) = (st.l0, if opts.trend { st.b0 } else { 0.0 });
    let mut seas = st.s0.clone();
    let mut out = Run {
        sse: 0.0,
        fitted: vec![f64::NAN; n],
        level: vec![f64::NAN; n],
        trend: vec![f64::NAN; n],
        season: vec![f64::NAN; n],
    };
    for (i, &xi) in x.iter().enumerate().skip(st.start) {
        let k = i - st.start;
        let stmp = if opts.seasonal.is_some() {
            seas[k]
        } else {
            0.0
        };
        let base = l + phi * b;
        let xhat = if mult { base * stmp } else { base + stmp };
        let res = xi - xhat;
        out.sse += res * res;
        let lnew = if mult {
            p.alpha * (xi / stmp) + (1.0 - p.alpha) * base
        } else {
            p.alpha * (xi - stmp) + (1.0 - p.alpha) * base
        };
        if opts.trend {
            b = p.beta * (lnew - l) + (1.0 - p.beta) * phi * b;
        }
        l = lnew;
        if opts.seasonal.is_some() {
            let s = if mult {
                p.gamma * (xi / l) + (1.0 - p.gamma) * stmp
            } else {
                p.gamma * (xi - l) + (1.0 - p.gamma) * stmp
            };
            seas.push(s);
            out.season[i] = s;
        }
        out.fitted[i] = xhat;
        out.level[i] = l;
        out.trend[i] = b;
    }
    out
}

fn start_values(x: &[f64], opts: &HoltWintersOptions) -> Result<Start, StatsError> {
    let n = x.len();
    match opts.seasonal {
        None if !opts.trend => Ok(Start {
            start: 1,
            l0: x[0],
            b0: 0.0,
            s0: Vec::new(),
        }),
        None => Ok(Start {
            start: 2,
            l0: x[1],
            b0: x[1] - x[0],
            s0: Vec::new(),
        }),
        Some(kind) => {
            let f = opts.period;
            if f < 2 {
                return Err(StatsError::InvalidParameter(format!(
                    "seasonal period must be at least 2, got {f}"
                )));
            }
            if n < 2 * f + 1 {
                return Err(StatsError::TooFewValues {
                    needed: 2 * f + 1,
                    got: n,
                });
            }
            let dk = match kind {
                SeasonalType::Additive => DecomposeKind::Additive,
                SeasonalType::Multiplicative => DecomposeKind::Multiplicative,
            };
            let st = decompose(&x[..2 * f], f, dk)?;
            let dat: Vec<f64> = st.trend.iter().copied().filter(|v| !v.is_nan()).collect();
            let t: Vec<f64> = (1..=dat.len()).map(|i| i as f64).collect();
            let fit = ols(&[vec![1.0; dat.len()], t], &dat)
                .ok_or_else(|| StatsError::InvalidParameter("cannot fit start trend".into()))?;
            Ok(Start {
                start: f,
                l0: fit.coef[0],
                b0: fit.coef[1],
                s0: st.figure,
            })
        }
    }
}

/// Fits an exponential smoothing model (R `HoltWinters`; see the module docs).
pub fn holt_winters(x: &[f64], opts: &HoltWintersOptions) -> Result<HoltWinters, StatsError> {
    check_finite(x, 3)?;
    let st = start_values(x, opts)?;
    if x.len() <= st.start {
        return Err(StatsError::TooFewValues {
            needed: st.start + 1,
            got: x.len(),
        });
    }
    for (name, v) in [
        ("alpha", opts.alpha),
        ("beta", opts.beta),
        ("gamma", opts.gamma),
        ("phi", opts.phi),
    ] {
        if let Some(v) = v
            && !(0.0..=1.0).contains(&v)
        {
            return Err(StatsError::InvalidParameter(format!(
                "{name} must be in [0, 1], got {v}"
            )));
        }
    }
    // Free parameters: (slot, start value); slots 0 α, 1 β, 2 γ, 3 φ.
    let mut free: Vec<(usize, f64)> = Vec::new();
    if opts.alpha.is_none() {
        free.push((0, 0.3));
    }
    if opts.trend && opts.beta.is_none() {
        free.push((1, 0.1));
    }
    if opts.seasonal.is_some() && opts.gamma.is_none() {
        free.push((2, 0.1));
    }
    if opts.damped && opts.phi.is_none() {
        free.push((3, 0.9));
    }
    let base = [
        opts.alpha.unwrap_or(0.3),
        opts.beta.unwrap_or(0.1),
        opts.gamma.unwrap_or(0.1),
        opts.phi.unwrap_or(0.9),
    ];
    let logistic = |u: f64| 1.0 / (1.0 + (-u).exp());
    let make = |raw: &[f64]| {
        let mut v = base;
        for (&(slot, _), &u) in free.iter().zip(raw) {
            v[slot] = logistic(u);
        }
        Params {
            alpha: v[0],
            beta: v[1],
            gamma: v[2],
            phi: v[3],
        }
    };
    let raw0: Vec<f64> = free.iter().map(|&(_, s)| (s / (1.0 - s)).ln()).collect();
    let raw = if free.is_empty() {
        raw0
    } else {
        let mut f = |raw: &[f64]| run(x, &st, make(raw), opts).sse;
        minimize(&mut f, &raw0, &vec![0.5; free.len()]).0
    };
    let p = make(&raw);
    let r = run(x, &st, p, opts);
    let residuals: Vec<f64> = (st.start..x.len()).map(|i| x[i] - r.fitted[i]).collect();
    Ok(HoltWinters {
        alpha: p.alpha,
        beta: if opts.trend { p.beta } else { f64::NAN },
        gamma: if opts.seasonal.is_some() {
            p.gamma
        } else {
            f64::NAN
        },
        phi: if opts.damped { p.phi } else { 1.0 },
        start: st.start,
        level0: st.l0,
        trend0: if opts.trend { st.b0 } else { 0.0 },
        season0: st.s0,
        fitted: r.fitted,
        level: r.level,
        trend: r.trend,
        season: r.season,
        sse: r.sse,
        has_trend: opts.trend,
        seasonal: opts.seasonal,
        period: opts.period,
        residuals,
    })
}

impl HoltWinters {
    /// One-step errors `xₜ − x̂ₜ` from `start` on.
    pub fn residuals(&self) -> &[f64] {
        &self.residuals
    }

    /// Forecasts `h` steps ahead (R `predict.HoltWinters`): `l + (φ + … + φʰ) b`, plus or
    /// times the matching seasonal value. Prediction intervals at `level` use R's variance
    /// `var(e) (1 + Σ_{j<h} ψⱼ²)` with `ψⱼ = α(1 + β Σ_{i≤j} φⁱ) + [j mod f = 0] γ(1 − α)`;
    /// they are NaN for multiplicative seasonality.
    pub fn forecast(&self, h: usize, level: f64) -> Result<Forecast, StatsError> {
        check_level(level)?;
        let n = self.level.len();
        let l = self.level[n - 1];
        let b = if self.has_trend {
            self.trend[n - 1]
        } else {
            0.0
        };
        let f = self.period.max(1);
        let last_season: Vec<f64> = if self.seasonal.is_some() {
            // The last f seasonal states, oldest first, including start values if needed.
            let mut all = self.season0.clone();
            all.extend(self.season[self.start..].iter().copied());
            all[all.len() - f..].to_vec()
        } else {
            Vec::new()
        };
        let m = self.residuals.len() as f64;
        let mean_e = self.residuals.iter().sum::<f64>() / m;
        let var_e = self
            .residuals
            .iter()
            .map(|e| (e - mean_e).powi(2))
            .sum::<f64>()
            / (m - 1.0);
        let beta = if self.has_trend { self.beta } else { 0.0 };
        let gamma = if self.seasonal.is_some() {
            self.gamma
        } else {
            0.0
        };
        let z = qnorm(0.5 + level / 2.0);
        let mut fc = Forecast {
            mean: Vec::with_capacity(h),
            se: Vec::with_capacity(h),
            lower: Vec::with_capacity(h),
            upper: Vec::with_capacity(h),
            level,
        };
        let (mut damp, mut pw) = (0.0, 1.0);
        let mut psi_sq = 0.0;
        for k in 1..=h {
            pw *= self.phi;
            damp += pw;
            let base = l + damp * b;
            let mean = match self.seasonal {
                None => base,
                Some(SeasonalType::Additive) => base + last_season[(k - 1) % f],
                Some(SeasonalType::Multiplicative) => base * last_season[(k - 1) % f],
            };
            if k > 1 {
                // ψ_{k−1} uses Σ_{i≤k−1} φⁱ, which is `damp − pw`.
                let j = k - 1;
                let seasonal_term = if j % f == 0 {
                    gamma * (1.0 - self.alpha)
                } else {
                    0.0
                };
                let psi = self.alpha * (1.0 + beta * (damp - pw)) + seasonal_term;
                psi_sq += psi * psi;
            }
            let se = if self.seasonal == Some(SeasonalType::Multiplicative) {
                f64::NAN
            } else {
                (var_e * (1.0 + psi_sq)).sqrt()
            };
            fc.mean.push(mean);
            fc.se.push(se);
            fc.lower.push(mean - z * se);
            fc.upper.push(mean + z * se);
        }
        Ok(fc)
    }
}
