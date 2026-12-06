//! Survival analysis (WP-702): Kaplan–Meier estimate and the log-rank test family,
//! following R's `survival` package.
//!
//! | Function | R |
//! |---|---|
//! | [`kaplan_meier`], [`kaplan_meier_groups`] | `survfit(Surv(time, event) ~ 1)` (`~ group`) |
//! | [`log_rank_test`] | `survdiff(Surv(time, event) ~ group, rho = 0)` (`rho = 1`: Peto–Peto) |
//!
//! # Conventions
//!
//! - `events[i]` is `true` for an event (death, failure) at `times[i]` and `false` for a
//!   right-censored observation. Censoring at an event time counts after the events (the
//!   censored subject is still at risk at that time).
//! - **Missing values:** observations with a NaN or infinite time are dropped.
//! - **Greenwood variance:** `Var Ŝ(t) = Ŝ(t)² Σ_{tᵢ ≤ t} dᵢ / (nᵢ (nᵢ − dᵢ))`.
//! - **Confidence intervals** use [`KmConfType`], default log-log (SAS, Stata);
//!   R `survfit` defaults to `conf.type = "log"`.
//! - **Median survival** is the smallest time with `Ŝ(t) ≤ 0.5`; where the curve is exactly
//!   0.5 on an interval it is the midpoint of that interval (as R). Its confidence limits
//!   are the same quantity read off the upper and lower confidence curves (R
//!   `print.survfit`, Brookmeyer & Crowley 1982). NaN when not reached.

use std::collections::BTreeMap;

use statrs::distribution::{ChiSquared, ContinuousCDF};

use super::nonparametric::std_normal;
use super::{StatsError, TestResult, check_alpha};

/// Transformation of the pointwise Kaplan–Meier confidence interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KmConfType {
    /// `Ŝ ± z·SE`, clipped to [0, 1] (R `conf.type = "plain"`).
    Plain,
    /// Symmetric on `log Ŝ`: `Ŝ·exp(±z·σ)` with `σ² = Σ d/(n(n−d))`, upper limit clipped to
    /// 1 (R `conf.type = "log"`, the R default).
    Log,
    /// Symmetric on `log(−log Ŝ)`: `Ŝ^exp(±z·σ / log Ŝ)` (R `conf.type = "log-log"`).
    #[default]
    LogLog,
}

/// Options of [`kaplan_meier`] and [`kaplan_meier_groups`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KmOptions {
    /// Confidence level of the pointwise intervals and of the median interval, in (0, 1).
    /// Default 0.95.
    pub conf_level: f64,
    /// Transformation of the confidence interval. Default log-log.
    pub conf_type: KmConfType,
}

impl Default for KmOptions {
    fn default() -> Self {
        Self {
            conf_level: 0.95,
            conf_type: KmConfType::LogLog,
        }
    }
}

/// A Kaplan–Meier survival curve, as returned by [`kaplan_meier`].
///
/// The step vectors have one entry per distinct observed time (event or censoring), in
/// ascending order, like R's `summary(survfit(...), censored = TRUE)`. The curve is 1
/// before the first time and `survival[k]` on `[time[k], time[k + 1])`.
#[derive(Clone, Debug, PartialEq)]
pub struct KaplanMeier {
    /// Number of observations used.
    pub n: usize,
    /// Observations dropped because their time was NaN or infinite.
    pub missing: usize,
    /// Number of events.
    pub events: usize,
    /// Distinct observed times.
    pub time: Vec<f64>,
    /// Number at risk just before each time (observations with time `≥ time[k]`).
    pub n_risk: Vec<usize>,
    /// Number of events at each time.
    pub n_event: Vec<usize>,
    /// Number censored at each time.
    pub n_censor: Vec<usize>,
    /// Survival estimate `Ŝ(time[k])` (after the events at that time).
    pub survival: Vec<f64>,
    /// Greenwood standard error of `Ŝ` (0 while `Ŝ = 1`, NaN once `Ŝ = 0`).
    pub std_err: Vec<f64>,
    /// Lower pointwise confidence limit ((1, 1) while `Ŝ = 1`, NaN once `Ŝ = 0` except for
    /// the plain interval).
    pub lower: Vec<f64>,
    /// Upper pointwise confidence limit.
    pub upper: Vec<f64>,
    /// Confidence level of the intervals.
    pub conf_level: f64,
    /// Transformation of the intervals.
    pub conf_type: KmConfType,
    /// Median survival time (NaN if the curve does not reach 0.5).
    pub median: f64,
    /// Confidence interval of the median (NaN limits where the confidence curves do not
    /// reach 0.5).
    pub median_ci: (f64, f64),
}

impl KaplanMeier {
    /// Survival estimate `Ŝ(t)` (1 before the first observed time).
    pub fn survival_at(&self, t: f64) -> f64 {
        match self.time.partition_point(|&s| s <= t) {
            0 => 1.0,
            k => self.survival[k - 1],
        }
    }

    /// Number at risk at time `t`: observations with time `≥ t` (for risk tables).
    pub fn n_risk_at(&self, t: f64) -> usize {
        let k = self.time.partition_point(|&s| s < t);
        self.n_risk.get(k).copied().unwrap_or(0)
    }
}

fn check_conf(conf: f64) -> Result<(), StatsError> {
    check_alpha(conf).map_err(|_| {
        StatsError::InvalidParameter(format!("confidence level must be in (0, 1), got {conf}"))
    })
}

fn check_lengths(a: usize, b: usize) -> Result<(), StatsError> {
    if a == b {
        Ok(())
    } else {
        Err(StatsError::LengthMismatch { a, b })
    }
}

/// Kaplan–Meier estimate of the survival function of right-censored `times` with
/// `events` flags (see the module docs), with Greenwood standard errors, pointwise
/// confidence intervals and the median survival time with its interval.
///
/// Fails if the slices differ in length, no time is finite, or the confidence level is
/// outside (0, 1).
pub fn kaplan_meier(
    times: &[f64],
    events: &[bool],
    opts: &KmOptions,
) -> Result<KaplanMeier, StatsError> {
    check_conf(opts.conf_level)?;
    check_lengths(times.len(), events.len())?;
    let mut obs: Vec<(f64, bool)> = times
        .iter()
        .zip(events)
        .filter(|(t, _)| t.is_finite())
        .map(|(&t, &e)| (t, e))
        .collect();
    if obs.is_empty() {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    obs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let z = std_normal().inverse_cdf(0.5 + opts.conf_level / 2.0);

    let n = obs.len();
    let mut km = KaplanMeier {
        n,
        missing: times.len() - n,
        events: obs.iter().filter(|o| o.1).count(),
        time: Vec::new(),
        n_risk: Vec::new(),
        n_event: Vec::new(),
        n_censor: Vec::new(),
        survival: Vec::new(),
        std_err: Vec::new(),
        lower: Vec::new(),
        upper: Vec::new(),
        conf_level: opts.conf_level,
        conf_type: opts.conf_type,
        median: f64::NAN,
        median_ci: (f64::NAN, f64::NAN),
    };
    let (mut at_risk, mut s, mut green) = (n, 1.0, 0.0);
    for group in obs.chunk_by(|a, b| a.0 == b.0) {
        let d = group.iter().filter(|o| o.1).count();
        if d > 0 {
            s *= 1.0 - d as f64 / at_risk as f64;
            green += if d < at_risk {
                d as f64 / (at_risk as f64 * (at_risk - d) as f64)
            } else {
                f64::INFINITY
            };
        }
        let sigma = green.sqrt();
        let (se, lo, hi) = if s >= 1.0 {
            (0.0, 1.0, 1.0)
        } else if s <= 0.0 {
            match opts.conf_type {
                KmConfType::Plain => (f64::NAN, 0.0, 0.0),
                _ => (f64::NAN, f64::NAN, f64::NAN),
            }
        } else {
            let se = s * sigma;
            let (lo, hi) = match opts.conf_type {
                KmConfType::Plain => ((s - z * se).max(0.0), (s + z * se).min(1.0)),
                KmConfType::Log => (s * (-z * sigma).exp(), (s * (z * sigma).exp()).min(1.0)),
                KmConfType::LogLog => {
                    let w = z * sigma / s.ln().abs();
                    (s.powf(w.exp()), s.powf((-w).exp()))
                }
            };
            (se, lo, hi)
        };
        km.time.push(group[0].0);
        km.n_risk.push(at_risk);
        km.n_event.push(d);
        km.n_censor.push(group.len() - d);
        km.survival.push(s);
        km.std_err.push(se);
        km.lower.push(lo);
        km.upper.push(hi);
        at_risk -= group.len();
    }
    km.median = median_of(&km.time, &km.survival);
    // The lower survival band reaches 0.5 first, so it gives the lower limit of the median
    // time and the upper band the upper limit (R: survfit's 0.95LCL, 0.95UCL).
    km.median_ci = (
        median_of(&km.time, &km.lower),
        median_of(&km.time, &km.upper),
    );
    Ok(km)
}

/// Smallest time where the step curve `s` is `≤ 0.5` (NaN values skipped); if it equals
/// 0.5 there, the midpoint up to the next time where it drops below.
fn median_of(time: &[f64], s: &[f64]) -> f64 {
    const TOL: f64 = 1e-10;
    let Some(k) = (0..s.len()).find(|&k| s[k] <= 0.5 + TOL) else {
        return f64::NAN;
    };
    if (s[k] - 0.5).abs() <= TOL
        && let Some(j) = (k + 1..s.len()).find(|&j| s[j] < 0.5 - TOL)
    {
        return (time[k] + time[j]) / 2.0;
    }
    time[k]
}

/// Kaplan–Meier curves per group: observation `i` belongs to the group `groups[i]`.
/// Groups are returned in ascending key order. Fails like [`kaplan_meier`] (also when a
/// group has no finite time).
pub fn kaplan_meier_groups<K: Ord + Clone>(
    times: &[f64],
    events: &[bool],
    groups: &[K],
    opts: &KmOptions,
) -> Result<Vec<(K, KaplanMeier)>, StatsError> {
    check_lengths(times.len(), events.len())?;
    check_lengths(times.len(), groups.len())?;
    let mut map: BTreeMap<&K, (Vec<f64>, Vec<bool>)> = BTreeMap::new();
    for ((t, e), k) in times.iter().zip(events).zip(groups) {
        let entry = map.entry(k).or_default();
        entry.0.push(*t);
        entry.1.push(*e);
    }
    map.into_iter()
        .map(|(k, (t, e))| Ok((k.clone(), kaplan_meier(&t, &e, opts)?)))
        .collect()
}

/// Weight of each event time in [`log_rank_test`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurvivalWeight {
    /// Weight 1: the (Mantel–Cox) log-rank test, R `survdiff(rho = 0)`.
    #[default]
    LogRank,
    /// Weight `Ŝ(t−)`, the pooled Kaplan–Meier estimate just before `t`: the Peto–Peto
    /// modification of the Wilcoxon test, R `survdiff(rho = 1)`.
    PetoPeto,
    /// Weight `n(t)`, the number at risk: the Gehan–Breslow generalised Wilcoxon test.
    GehanWilcoxon,
}

/// Result of [`log_rank_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct LogRankTest<K> {
    /// Group keys in ascending order.
    pub groups: Vec<K>,
    /// Number of observations per group.
    pub n: Vec<usize>,
    /// Weighted number of events per group, `Σ w(t) d_g(t)` (the event count for the
    /// log-rank weight), like R's `obs`.
    pub observed: Vec<f64>,
    /// Weighted expected number of events per group, `Σ w(t) d(t) n_g(t) / n(t)`, like R's
    /// `exp`.
    pub expected: Vec<f64>,
    /// Covariance matrix of `observed − expected` (row-major, `k × k`), R's `var`.
    pub variance: Vec<f64>,
    /// The weight used.
    pub weight: SurvivalWeight,
    /// Degrees of freedom: the rank of [`LogRankTest::variance`], normally `k − 1`.
    pub df: usize,
    /// The test of equal survival: χ² statistic and its p-value.
    pub test: TestResult,
}

/// Log-rank test (or a weighted variant, see [`SurvivalWeight`]) of equal survival in the
/// `k ≥ 2` groups given by `groups`, with right-censored `times` and `events` flags.
///
/// At each event time `t` with `n` at risk and `d` events, group `g` contributes
/// `U_g += w (d_g − d n_g/n)` and `V_gh += w² d (n − d)/(n − 1) · n_g/n (δ_gh − n_h/n)`;
/// `χ² = Uᵀ V⁻ U` with a generalised inverse (R `survdiff`), on `rank(V)` degrees of
/// freedom. Fails on length mismatch, an alpha outside (0, 1), or fewer than two groups
/// with finite times.
pub fn log_rank_test<K: Ord + Clone>(
    times: &[f64],
    events: &[bool],
    groups: &[K],
    weight: SurvivalWeight,
    alpha: f64,
) -> Result<LogRankTest<K>, StatsError> {
    check_alpha(alpha)?;
    check_lengths(times.len(), events.len())?;
    check_lengths(times.len(), groups.len())?;
    let mut index: BTreeMap<&K, usize> = BTreeMap::new();
    for (t, k) in times.iter().zip(groups) {
        if t.is_finite() {
            index.insert(k, 0);
        }
    }
    let ng = index.len();
    if ng < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "log-rank test needs at least two groups, got {ng}"
        )));
    }
    for (i, v) in index.values_mut().enumerate() {
        *v = i;
    }
    let mut obs: Vec<(f64, bool, usize)> = (0..times.len())
        .filter(|&i| times[i].is_finite())
        .map(|i| (times[i], events[i], index[&groups[i]]))
        .collect();
    obs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

    let mut n_g = vec![0usize; ng];
    for o in &obs {
        n_g[o.2] += 1;
    }
    let sizes = n_g.clone();
    let mut observed = vec![0.0; ng];
    let mut expected = vec![0.0; ng];
    let mut var = vec![0.0; ng * ng];
    let mut d_g = vec![0usize; ng];
    let mut s_minus = 1.0;
    for group in obs.chunk_by(|a, b| a.0 == b.0) {
        let n: usize = n_g.iter().sum();
        d_g.fill(0);
        for o in group.iter().filter(|o| o.1) {
            d_g[o.2] += 1;
        }
        let d: usize = d_g.iter().sum();
        if d > 0 {
            let (nf, df) = (n as f64, d as f64);
            let w = match weight {
                SurvivalWeight::LogRank => 1.0,
                SurvivalWeight::PetoPeto => s_minus,
                SurvivalWeight::GehanWilcoxon => nf,
            };
            let factor = if n > 1 {
                df * (nf - df) / (nf - 1.0)
            } else {
                0.0
            };
            for g in 0..ng {
                let pg = n_g[g] as f64 / nf;
                observed[g] += w * d_g[g] as f64;
                expected[g] += w * df * pg;
                for h in 0..ng {
                    let delta = if g == h { 1.0 } else { 0.0 };
                    var[g * ng + h] += w * w * factor * pg * (delta - n_g[h] as f64 / nf);
                }
            }
            s_minus *= 1.0 - df / nf;
        }
        for o in group {
            n_g[o.2] -= 1;
        }
    }
    let u: Vec<f64> = observed.iter().zip(&expected).map(|(o, e)| o - e).collect();
    let (chi2, rank) = quad_form_ginv(&var, &u);
    let p = if rank > 0 {
        ChiSquared::new(rank as f64)
            .map(|c| c.sf(chi2))
            .unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    Ok(LogRankTest {
        groups: index.into_keys().cloned().collect(),
        n: sizes,
        observed,
        expected,
        variance: var,
        weight,
        df: rank,
        test: TestResult::new(chi2, p, alpha),
    })
}

/// `uᵀ A⁻ u` for the symmetric positive semidefinite `A` (row-major), with the generalised
/// inverse of an `LDLᵀ` factorisation that drops (near-)zero pivots, and the rank of `A`.
fn quad_form_ginv(a: &[f64], u: &[f64]) -> (f64, usize) {
    let p = u.len();
    let tol = 1e-9 * (0..p).map(|i| a[i * p + i].abs()).fold(0.0, f64::max);
    let mut l = vec![0.0f64; p * p];
    let mut dg = vec![0.0f64; p];
    for j in 0..p {
        let d = a[j * p + j] - (0..j).map(|k| l[j * p + k].powi(2) * dg[k]).sum::<f64>();
        if d <= tol {
            continue;
        }
        dg[j] = d;
        l[j * p + j] = 1.0;
        for i in j + 1..p {
            let s = a[i * p + j]
                - (0..j)
                    .map(|k| l[i * p + k] * l[j * p + k] * dg[k])
                    .sum::<f64>();
            l[i * p + j] = s / d;
        }
    }
    let mut y = vec![0.0; p];
    let (mut q, mut rank) = (0.0, 0);
    for j in 0..p {
        y[j] = u[j] - (0..j).map(|k| l[j * p + k] * y[k]).sum::<f64>();
        if dg[j] > 0.0 {
            q += y[j] * y[j] / dg[j];
            rank += 1;
        }
    }
    (q, rank)
}
