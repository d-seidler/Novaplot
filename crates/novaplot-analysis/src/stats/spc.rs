//! Statistical process control (STA-14): control-chart constants, Shewhart charts, run rules
//! and process capability.
//!
//! - [`SpcConstants`] holds the factors d2, d3, c4, A2, A3, B3, B4, D3, D4 and E2 for a
//!   subgroup size. They are computed, not tabulated: [`d2`] and [`d3`] integrate the
//!   distribution of the range of `n` standard normal values numerically, [`c4`] uses the
//!   gamma function.
//! - Variables charts: [`xbar_r`], [`xbar_s`] (also unequal subgroup sizes) and
//!   [`individuals_mr`], each a [`VariablesChart`] (location and dispersion chart plus the
//!   sigma estimate). Limits come from all points, from a phase-I subset or from a given
//!   mean and sigma ([`Baseline`]).
//! - Attributes charts: [`p_chart`] (variable sample sizes), [`np_chart`], [`c_chart`],
//!   [`u_chart`].
//! - Run rules on standardized points ([`ControlChart::z_scores`]): [`run_rule`],
//!   [`western_electric`], [`nelson`].
//! - Capability indices Cp, Cpk, Pp, Ppk, Cpm with confidence intervals: [`capability`].
//!
//! All limits are `centre ± k·σ_point` with `k` = [`ChartOptions::sigma_multiplier`]
//! (default 3, which reproduces the tabulated factors); lower limits of charts of
//! non-negative statistics (ranges, standard deviations, proportions, counts) are clipped at 0.

use statrs::distribution::{ChiSquared, Continuous, ContinuousCDF, Normal};
use statrs::function::gamma::ln_gamma;

use super::{NeumaierSum, StatsError, central_moments, check_alpha};

/// Largest subgroup size (or moving-range span) [`SpcConstants::new`] accepts.
pub const MAX_SUBGROUP: usize = 100;

/// Half-width of the integration range for the normal variable in [`d2`] and [`d3`].
const X_MAX: f64 = 9.0;

fn std_normal() -> Normal {
    Normal::new(0.0, 1.0).expect("valid standard normal")
}

/// Composite Simpson rule over `m` (even) intervals of width `h`, `f(i)` the value at node `i`.
fn simpson(m: usize, h: f64, f: impl Fn(usize) -> f64) -> f64 {
    let mut s = f(0) + f(m);
    for i in 1..m {
        s += if i % 2 == 1 { 4.0 } else { 2.0 } * f(i);
    }
    s * h / 3.0
}

/// Mean of the range of `n` independent standard normal values (`d2`), NaN for `n < 2`.
///
/// `d2 = ∫ (1 − Φ(x)ⁿ − (1 − Φ(x))ⁿ) dx`, integrated with Simpson's rule (step 0.01 on
/// [−9, 9]); accurate to about 1e-9 for `n ≤ 100`.
pub fn d2(n: usize) -> f64 {
    if n < 2 {
        return f64::NAN;
    }
    const H: f64 = 0.01;
    let nd = std_normal();
    let m = (2.0 * X_MAX / H).round() as usize;
    let k = n as i32;
    simpson(m, H, |i| {
        let x = -X_MAX + i as f64 * H;
        1.0 - nd.cdf(x).powi(k) - nd.cdf(-x).powi(k)
    })
}

/// Standard deviation of the range of `n` independent standard normal values (`d3`), NaN
/// for `n < 2`.
///
/// With `F(w) = n ∫ φ(x) (Φ(x + w) − Φ(x))ⁿ⁻¹ dx` the distribution function of the range,
/// `E[W²] = 2 ∫₀^∞ w (1 − F(w)) dw` and `d3 = √(E[W²] − d2²)`; both integrals use Simpson's
/// rule with step 0.02 (`x` on [−9, 9], `w` on [0, 12]). Accurate to about 1e-7 for `n ≤ 100`.
pub fn d3(n: usize) -> f64 {
    if n < 2 {
        return f64::NAN;
    }
    const H: f64 = 0.02;
    const W_MAX: f64 = 12.0;
    let nd = std_normal();
    let mx = (2.0 * X_MAX / H).round() as usize;
    let mw = (W_MAX / H).round() as usize;
    // x and x + w lie on the same grid, so Φ is evaluated once per node.
    let cdf: Vec<f64> = (0..=mx + mw)
        .map(|i| nd.cdf(-X_MAX + i as f64 * H))
        .collect();
    let pdf: Vec<f64> = (0..=mx).map(|i| nd.pdf(-X_MAX + i as f64 * H)).collect();
    let k = (n - 1) as i32;
    let nf = n as f64;
    let tail = |j: usize| {
        let f = simpson(mx, H, |i| pdf[i] * (cdf[i + j] - cdf[i]).powi(k));
        (1.0 - nf * f).max(0.0)
    };
    let ew2 = 2.0 * simpson(mw, H, |j| j as f64 * H * tail(j));
    let d2 = d2(n);
    (ew2 - d2 * d2).max(0.0).sqrt()
}

/// Bias factor of the sample standard deviation of `n` normal values,
/// `c4 = √(2/(n − 1)) Γ(n/2) / Γ((n − 1)/2)`, so that `E[s] = c4 σ`. NaN for `n < 2`.
pub fn c4(n: usize) -> f64 {
    if n < 2 {
        return f64::NAN;
    }
    let nf = n as f64;
    (2.0 / (nf - 1.0)).sqrt() * (ln_gamma(nf / 2.0) - ln_gamma((nf - 1.0) / 2.0)).exp()
}

/// Control-chart factors for subgroup size `n` (3-sigma limits), named as in the tables of
/// ASTM E2587 and Montgomery, *Introduction to Statistical Quality Control*, Appendix VI.
#[allow(non_snake_case)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpcConstants {
    /// Subgroup size.
    pub n: usize,
    /// Mean of the range of `n` standard normal values ([`d2`]).
    pub d2: f64,
    /// Standard deviation of that range ([`d3`]).
    pub d3: f64,
    /// Bias factor of the sample standard deviation ([`c4`]).
    pub c4: f64,
    /// X̄ chart limits from R̄: `x̿ ± A2 R̄`, `A2 = 3 / (d2 √n)`.
    pub A2: f64,
    /// X̄ chart limits from S̄: `x̿ ± A3 S̄`, `A3 = 3 / (c4 √n)`.
    pub A3: f64,
    /// S chart lower limit `B3 S̄`, `B3 = max(0, 1 − 3 √(1 − c4²) / c4)`.
    pub B3: f64,
    /// S chart upper limit `B4 S̄`, `B4 = 1 + 3 √(1 − c4²) / c4`.
    pub B4: f64,
    /// R chart lower limit `D3 R̄`, `D3 = max(0, 1 − 3 d3 / d2)`.
    pub D3: f64,
    /// R chart upper limit `D4 R̄`, `D4 = 1 + 3 d3 / d2`.
    pub D4: f64,
    /// Individuals chart limits from the mean moving range of span `n`: `x̄ ± E2 MR̄`,
    /// `E2 = 3 / d2` (2.660 for the usual span 2).
    pub E2: f64,
}

impl SpcConstants {
    /// The factors for subgroup size `n`, `2 ≤ n ≤` [`MAX_SUBGROUP`].
    pub fn new(n: usize) -> Result<Self, StatsError> {
        if !(2..=MAX_SUBGROUP).contains(&n) {
            return Err(StatsError::InvalidParameter(format!(
                "subgroup size must be in 2..={MAX_SUBGROUP}, got {n}"
            )));
        }
        let (d2, d3, c4) = (d2(n), d3(n), c4(n));
        let rn = (n as f64).sqrt();
        let s = (1.0 - c4 * c4).sqrt() / c4;
        Ok(Self {
            n,
            d2,
            d3,
            c4,
            A2: 3.0 / (d2 * rn),
            A3: 3.0 / (c4 * rn),
            B3: (1.0 - 3.0 * s).max(0.0),
            B4: 1.0 + 3.0 * s,
            D3: (1.0 - 3.0 * d3 / d2).max(0.0),
            D4: 1.0 + 3.0 * d3 / d2,
            E2: 3.0 / d2,
        })
    }
}

/// Where the centre line and sigma of a variables chart come from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Baseline {
    /// Estimated from all points.
    #[default]
    All,
    /// Estimated from the first `k` subgroups (observations for [`individuals_mr`]), the
    /// phase-I data; the limits are then applied to all points.
    PhaseOne(usize),
    /// Known process mean and standard deviation.
    Given {
        /// Process mean (centre line of the location chart).
        mean: f64,
        /// Process standard deviation.
        sigma: f64,
    },
}

/// Options of the variables charts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartOptions {
    /// Source of centre line and sigma. Default [`Baseline::All`].
    pub baseline: Baseline,
    /// Limits are `centre ± k σ_point` with this `k`. Default 3.
    pub sigma_multiplier: f64,
    /// Number of consecutive observations per moving range ([`individuals_mr`] only).
    /// Default 2.
    pub span: usize,
}

impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            baseline: Baseline::All,
            sigma_multiplier: 3.0,
            span: 2,
        }
    }
}

/// One control chart: the plotted statistic with centre line and limits per point.
///
/// Points without a statistic (the first `span − 1` moving ranges) are NaN in all four
/// vectors.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlChart {
    /// Plotted statistic per point (subgroup mean, range, proportion, …).
    pub statistic: Vec<f64>,
    /// Centre line per point.
    pub center: Vec<f64>,
    /// Lower control limit per point (clipped at 0 for non-negative statistics).
    pub lcl: Vec<f64>,
    /// Upper control limit per point.
    pub ucl: Vec<f64>,
    /// The `k` of the `k`-sigma limits.
    pub sigma_multiplier: f64,
}

impl ControlChart {
    /// Indices of points strictly outside their limits.
    pub fn beyond_limits(&self) -> Vec<usize> {
        (0..self.statistic.len())
            .filter(|&i| self.statistic[i] > self.ucl[i] || self.statistic[i] < self.lcl[i])
            .collect()
    }

    /// Points in sigma units, `(statistic − centre) / σ_point` with
    /// `σ_point = (UCL − centre) / k` (the upper limit is never clipped), as needed by the
    /// run rules ([`run_rule`]).
    pub fn z_scores(&self) -> Vec<f64> {
        let k = self.sigma_multiplier;
        (0..self.statistic.len())
            .map(|i| (self.statistic[i] - self.center[i]) / ((self.ucl[i] - self.center[i]) / k))
            .collect()
    }
}

/// A variables chart pair, as returned by [`xbar_r`], [`xbar_s`] and [`individuals_mr`].
#[derive(Clone, Debug, PartialEq)]
pub struct VariablesChart {
    /// Location chart (subgroup means or individual values).
    pub location: ControlChart,
    /// Dispersion chart (ranges, standard deviations or moving ranges).
    pub dispersion: ControlChart,
    /// Process mean used as centre line of the location chart.
    pub mean: f64,
    /// Process (within-subgroup) standard deviation the limits are based on: `R̄/d2`,
    /// `S̄/c4`, `MR̄/d2` or the given sigma. Pass it to [`capability`] as within sigma.
    pub sigma: f64,
}

fn mean(x: &[f64]) -> f64 {
    let mut s = NeumaierSum::default();
    x.iter().for_each(|&v| s.add(v));
    s.total() / x.len() as f64
}

fn check_multiplier(k: f64) -> Result<(), StatsError> {
    if k > 0.0 && k.is_finite() {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "sigma multiplier must be positive, got {k}"
        )))
    }
}

fn check_finite(x: &[f64], what: &str) -> Result<(), StatsError> {
    if x.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "{what} must be finite"
        )))
    }
}

/// Number of leading points the estimate uses: all `len`, or `k` for phase I
/// (`min ≤ k ≤ len`).
fn phase_one_len(k: Option<usize>, len: usize, min: usize) -> Result<usize, StatsError> {
    match k {
        None if len < min => Err(StatsError::TooFewValues {
            needed: min,
            got: len,
        }),
        None => Ok(len),
        Some(k) if k < min || k > len => Err(StatsError::InvalidParameter(format!(
            "phase-I size must be in {min}..={len}, got {k}"
        ))),
        Some(k) => Ok(k),
    }
}

/// Checks a given mean/sigma, or returns the phase-I length to estimate them from.
fn baseline_len(
    baseline: Baseline,
    len: usize,
    min: usize,
) -> Result<Result<(f64, f64), usize>, StatsError> {
    match baseline {
        Baseline::Given { mean, sigma } => {
            if mean.is_finite() && sigma > 0.0 && sigma.is_finite() {
                Ok(Ok((mean, sigma)))
            } else {
                Err(StatsError::InvalidParameter(format!(
                    "given mean must be finite and sigma positive, got {mean} and {sigma}"
                )))
            }
        }
        Baseline::All => phase_one_len(None, len, min).map(Err),
        Baseline::PhaseOne(k) => phase_one_len(Some(k), len, min).map(Err),
    }
}

fn nonzero_sigma(sigma: f64) -> Result<f64, StatsError> {
    if sigma > 0.0 {
        Ok(sigma)
    } else {
        Err(StatsError::ConstantData)
    }
}

/// Subgroups as slices: at least one, each with at least two finite values.
fn subgroup_slices<S: AsRef<[f64]>>(subgroups: &[S]) -> Result<Vec<&[f64]>, StatsError> {
    if subgroups.is_empty() {
        return Err(StatsError::TooFewValues { needed: 1, got: 0 });
    }
    let groups: Vec<&[f64]> = subgroups.iter().map(|s| s.as_ref()).collect();
    for g in &groups {
        if g.len() < 2 {
            return Err(StatsError::InvalidParameter(format!(
                "subgroups need at least 2 values, got {}",
                g.len()
            )));
        }
        check_finite(g, "subgroup values")?;
    }
    Ok(groups)
}

fn range(x: &[f64]) -> f64 {
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    hi - lo
}

/// A chart of a non-negative spread statistic with centre `c·σ` and sigma `s·σ` per point.
fn spread_chart(statistic: Vec<f64>, c: &[f64], s: &[f64], sigma: f64, k: f64) -> ControlChart {
    ControlChart {
        center: c.iter().map(|c| c * sigma).collect(),
        lcl: c
            .iter()
            .zip(s)
            .map(|(c, s)| ((c - k * s) * sigma).max(0.0))
            .collect(),
        ucl: c.iter().zip(s).map(|(c, s)| (c + k * s) * sigma).collect(),
        statistic,
        sigma_multiplier: k,
    }
}

/// A location chart with centre `mu` and sigma `se[i]` per point.
fn location_chart(statistic: Vec<f64>, mu: f64, se: &[f64], k: f64) -> ControlChart {
    ControlChart {
        center: vec![mu; statistic.len()],
        lcl: se.iter().map(|s| mu - k * s).collect(),
        ucl: se.iter().map(|s| mu + k * s).collect(),
        statistic,
        sigma_multiplier: k,
    }
}

/// X̄–R chart of subgroups of equal size `n` (2…[`MAX_SUBGROUP`]).
///
/// Estimated baseline: `μ = x̿` (mean of the subgroup means) and `σ = R̄ / d2` over the
/// baseline subgroups. X̄ chart `μ ± k σ/√n` (= `x̿ ± A2 R̄` for k = 3), R chart centre
/// `d2 σ` (= R̄) with limits `(d2 ± k d3) σ` (= `D3 R̄`, `D4 R̄`).
pub fn xbar_r<S: AsRef<[f64]>>(
    subgroups: &[S],
    opts: &ChartOptions,
) -> Result<VariablesChart, StatsError> {
    check_multiplier(opts.sigma_multiplier)?;
    let groups = subgroup_slices(subgroups)?;
    let n = groups[0].len();
    if let Some(g) = groups.iter().find(|g| g.len() != n) {
        return Err(StatsError::LengthMismatch { a: n, b: g.len() });
    }
    let c = SpcConstants::new(n)?;
    let means: Vec<f64> = groups.iter().map(|g| mean(g)).collect();
    let ranges: Vec<f64> = groups.iter().map(|g| range(g)).collect();
    let (mu, sigma) = match baseline_len(opts.baseline, groups.len(), 1)? {
        Ok(given) => given,
        Err(k) => (mean(&means[..k]), nonzero_sigma(mean(&ranges[..k]) / c.d2)?),
    };
    let k = opts.sigma_multiplier;
    let m = groups.len();
    let se = vec![sigma / (n as f64).sqrt(); m];
    Ok(VariablesChart {
        location: location_chart(means, mu, &se, k),
        dispersion: spread_chart(ranges, &vec![c.d2; m], &vec![c.d3; m], sigma, k),
        mean: mu,
        sigma,
    })
}

/// X̄–S chart; subgroups may differ in size (each at least 2), giving per-point limits.
///
/// Estimated baseline over the baseline subgroups: with equal sizes `μ = x̿` and
/// `σ = S̄ / c4(n)`; with unequal sizes `μ = Σnᵢx̄ᵢ / Σnᵢ` and `σ = s_p / c4(Σ(nᵢ − 1) + 1)`
/// with the pooled `s_p = √(Σ(nᵢ − 1)sᵢ² / Σ(nᵢ − 1))` (Minitab's unbiased pooled
/// estimate). X̄ chart `μ ± k σ/√nᵢ`, S chart centre `c4(nᵢ) σ` with limits
/// `(c4 ± k √(1 − c4²)) σ` (= `B3 S̄`, `B4 S̄` for equal sizes and k = 3).
pub fn xbar_s<S: AsRef<[f64]>>(
    subgroups: &[S],
    opts: &ChartOptions,
) -> Result<VariablesChart, StatsError> {
    check_multiplier(opts.sigma_multiplier)?;
    let groups = subgroup_slices(subgroups)?;
    let sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    let mut means = Vec::with_capacity(groups.len());
    let mut sds = Vec::with_capacity(groups.len());
    for g in &groups {
        let m = central_moments(g);
        means.push(m.mean);
        sds.push(m.sd_sample(g.len()));
    }
    let (mu, sigma) = match baseline_len(opts.baseline, groups.len(), 1)? {
        Ok(given) => given,
        Err(k) => {
            let sz = &sizes[..k];
            if sz.iter().all(|&n| n == sz[0]) {
                (mean(&means[..k]), mean(&sds[..k]) / c4(sz[0]))
            } else {
                let (mut sn, mut sx, mut sdf, mut ss) = (0.0, 0.0, 0.0, 0.0);
                for i in 0..k {
                    let n = sizes[i] as f64;
                    sn += n;
                    sx += n * means[i];
                    sdf += n - 1.0;
                    ss += (n - 1.0) * sds[i] * sds[i];
                }
                let sp = (ss / sdf).sqrt();
                (sx / sn, sp / c4(sdf as usize + 1))
            }
        }
    };
    let sigma = nonzero_sigma(sigma)?;
    let k = opts.sigma_multiplier;
    let se: Vec<f64> = sizes.iter().map(|&n| sigma / (n as f64).sqrt()).collect();
    let cs: Vec<f64> = sizes.iter().map(|&n| c4(n)).collect();
    let ss: Vec<f64> = cs.iter().map(|c| (1.0 - c * c).sqrt()).collect();
    Ok(VariablesChart {
        location: location_chart(means, mu, &se, k),
        dispersion: spread_chart(sds, &cs, &ss, sigma, k),
        mean: mu,
        sigma,
    })
}

/// Individuals and moving-range (I-MR) chart.
///
/// The moving range at `i` is the range of `x[i − span + 1 ..= i]` (NaN for the first
/// `span − 1` points). Estimated baseline over the first `k` observations (all, or
/// [`Baseline::PhaseOne`], `k ≥ span`): `μ = x̄`, `σ = MR̄ / d2(span)` with MR̄ the mean of
/// the moving ranges within them. Individuals chart `μ ± k σ` (= `x̄ ± E2 MR̄`), MR chart
/// centre `d2 σ` with limits `(d2 ± k d3) σ`.
pub fn individuals_mr(values: &[f64], opts: &ChartOptions) -> Result<VariablesChart, StatsError> {
    check_multiplier(opts.sigma_multiplier)?;
    check_finite(values, "values")?;
    let span = opts.span;
    let c = SpcConstants::new(span)?;
    let n = values.len();
    let mr: Vec<f64> = (0..n)
        .map(|i| {
            if i + 1 >= span {
                range(&values[i + 1 - span..=i])
            } else {
                f64::NAN
            }
        })
        .collect();
    let (mu, sigma) = match baseline_len(opts.baseline, n, span)? {
        Ok(given) => given,
        Err(k) => (
            mean(&values[..k]),
            nonzero_sigma(mean(&mr[span - 1..k]) / c.d2)?,
        ),
    };
    let k = opts.sigma_multiplier;
    let location = location_chart(values.to_vec(), mu, &vec![sigma; n], k);
    let mut dispersion = spread_chart(mr, &vec![c.d2; n], &vec![c.d3; n], sigma, k);
    for i in 0..(span - 1).min(n) {
        dispersion.center[i] = f64::NAN;
        dispersion.lcl[i] = f64::NAN;
        dispersion.ucl[i] = f64::NAN;
    }
    Ok(VariablesChart {
        location,
        dispersion,
        mean: mu,
        sigma,
    })
}

/// Where the centre line of an attributes chart comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AttributeBaseline {
    /// Estimated from all points.
    #[default]
    All,
    /// Estimated from the first `k` points (phase I).
    PhaseOne(usize),
    /// Known proportion defective (p, np charts) or defects per unit (c, u charts).
    Given(f64),
}

/// Options of the attributes charts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeOptions {
    /// Source of the centre line. Default [`AttributeBaseline::All`].
    pub baseline: AttributeBaseline,
    /// Limits are `centre ± k σ_point` with this `k`. Default 3.
    pub sigma_multiplier: f64,
}

impl Default for AttributeOptions {
    fn default() -> Self {
        Self {
            baseline: AttributeBaseline::All,
            sigma_multiplier: 3.0,
        }
    }
}

/// Shared p/u chart: rates `counts[i] / sizes[i]`, centre `r̄ = Σc / Σn` (or given), sigma
/// `√(var(r̄) / nᵢ)`; `proportion` checks `counts ≤ sizes` and `0 ≤ given ≤ 1`.
fn rate_chart(
    counts: &[f64],
    sizes: &[f64],
    opts: &AttributeOptions,
    proportion: bool,
) -> Result<ControlChart, StatsError> {
    check_multiplier(opts.sigma_multiplier)?;
    if counts.len() != sizes.len() {
        return Err(StatsError::LengthMismatch {
            a: counts.len(),
            b: sizes.len(),
        });
    }
    check_finite(counts, "counts")?;
    check_finite(sizes, "sample sizes")?;
    if counts.iter().any(|&c| c < 0.0) || sizes.iter().any(|&n| n <= 0.0) {
        return Err(StatsError::InvalidParameter(
            "counts must be non-negative and sample sizes positive".into(),
        ));
    }
    if proportion && counts.iter().zip(sizes).any(|(c, n)| c > n) {
        return Err(StatsError::InvalidParameter(
            "defectives must not exceed the sample size".into(),
        ));
    }
    let rbar = match opts.baseline {
        AttributeBaseline::Given(r) => {
            if !(r >= 0.0 && r.is_finite() && (!proportion || r <= 1.0)) {
                return Err(StatsError::InvalidParameter(format!(
                    "given centre line out of range: {r}"
                )));
            }
            r
        }
        AttributeBaseline::All => phase_one_len(None, counts.len(), 1)
            .map(|k| counts[..k].iter().sum::<f64>() / sizes[..k].iter().sum::<f64>())?,
        AttributeBaseline::PhaseOne(k) => phase_one_len(Some(k), counts.len(), 1)
            .map(|k| counts[..k].iter().sum::<f64>() / sizes[..k].iter().sum::<f64>())?,
    };
    let var = if proportion {
        rbar * (1.0 - rbar)
    } else {
        rbar
    };
    let k = opts.sigma_multiplier;
    let sd: Vec<f64> = sizes.iter().map(|n| (var / n).sqrt()).collect();
    Ok(ControlChart {
        statistic: counts.iter().zip(sizes).map(|(c, n)| c / n).collect(),
        center: vec![rbar; counts.len()],
        lcl: sd.iter().map(|s| (rbar - k * s).max(0.0)).collect(),
        ucl: sd.iter().map(|s| rbar + k * s).collect(),
        sigma_multiplier: k,
    })
}

/// p chart of the proportion defective `dᵢ / nᵢ`; sample sizes may vary.
///
/// Centre `p̄ = Σd / Σn` over the baseline points (or the given p), limits
/// `p̄ ± k √(p̄(1 − p̄)/nᵢ)` per point, the lower one clipped at 0.
pub fn p_chart(
    defectives: &[f64],
    sizes: &[f64],
    opts: &AttributeOptions,
) -> Result<ControlChart, StatsError> {
    rate_chart(defectives, sizes, opts, true)
}

/// np chart of the number defective `dᵢ` in samples of constant size `n`.
///
/// Centre `n p̄`, limits `n p̄ ± k √(n p̄ (1 − p̄))`, the lower one clipped at 0.
pub fn np_chart(
    defectives: &[f64],
    n: f64,
    opts: &AttributeOptions,
) -> Result<ControlChart, StatsError> {
    let mut chart = rate_chart(defectives, &vec![n; defectives.len()], opts, true)?;
    for v in [
        &mut chart.statistic,
        &mut chart.center,
        &mut chart.lcl,
        &mut chart.ucl,
    ] {
        v.iter_mut().for_each(|x| *x *= n);
    }
    Ok(chart)
}

/// c chart of the defect counts `cᵢ` per inspection unit (constant area of opportunity).
///
/// Centre `c̄` (mean count, or the given value), limits `c̄ ± k √c̄`, the lower one clipped
/// at 0.
pub fn c_chart(counts: &[f64], opts: &AttributeOptions) -> Result<ControlChart, StatsError> {
    rate_chart(counts, &vec![1.0; counts.len()], opts, false)
}

/// u chart of defects per unit `cᵢ / nᵢ` with `nᵢ` inspection units (may vary).
///
/// Centre `ū = Σc / Σn` (or the given value), limits `ū ± k √(ū / nᵢ)`, the lower one
/// clipped at 0.
pub fn u_chart(
    counts: &[f64],
    units: &[f64],
    opts: &AttributeOptions,
) -> Result<ControlChart, StatsError> {
    rate_chart(counts, units, opts, false)
}

/// A run (sensitizing) rule on standardized points `z` (in sigma units from the centre
/// line, see [`ControlChart::z_scores`]).
///
/// A rule fires at point `i` when the pattern it describes ends at `i`; for the "m of n"
/// rules point `i` itself must be one of the `m` points (windows at the start of the
/// series are shortened). Points exactly on the centre line belong to neither side; NaN
/// points break every pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunRule {
    /// One point more than 3σ from the centre line.
    Beyond3Sigma,
    /// Two of three consecutive points more than 2σ from the centre, on the same side.
    TwoOfThreeBeyond2Sigma,
    /// Four of five consecutive points more than 1σ from the centre, on the same side.
    FourOfFiveBeyond1Sigma,
    /// This many consecutive points on the same side of the centre line.
    SameSide(usize),
    /// This many consecutive points steadily increasing or decreasing.
    Trend(usize),
    /// This many consecutive points alternating up and down.
    Alternating(usize),
    /// This many consecutive points within 1σ of the centre (either side).
    WithinOneSigma(usize),
    /// This many consecutive points more than 1σ from the centre (either side).
    BeyondOneSigma(usize),
}

/// Western Electric rules 1–4.
pub const WESTERN_ELECTRIC: [RunRule; 4] = [
    RunRule::Beyond3Sigma,
    RunRule::TwoOfThreeBeyond2Sigma,
    RunRule::FourOfFiveBeyond1Sigma,
    RunRule::SameSide(8),
];

/// Nelson rules 1–8.
pub const NELSON: [RunRule; 8] = [
    RunRule::Beyond3Sigma,
    RunRule::SameSide(9),
    RunRule::Trend(6),
    RunRule::Alternating(14),
    RunRule::TwoOfThreeBeyond2Sigma,
    RunRule::FourOfFiveBeyond1Sigma,
    RunRule::WithinOneSigma(15),
    RunRule::BeyondOneSigma(8),
];

/// Indices of the points at which `rule` fires (ascending).
pub fn run_rule(z: &[f64], rule: RunRule) -> Vec<usize> {
    // Point i is the m-th of up to n points (window ending at i) beyond t on one side.
    let m_of_n = |i: usize, m: usize, n: usize, t: f64| {
        let w = &z[(i + 1).saturating_sub(n)..=i];
        [1.0, -1.0]
            .iter()
            .any(|s| s * z[i] > t && w.iter().filter(|&&v| s * v > t).count() >= m)
    };
    // The last `len` points ending at i all satisfy `p`.
    let run = |i: usize, len: usize, p: &dyn Fn(&[f64]) -> bool| {
        len > 0 && i + 1 >= len && p(&z[i + 1 - len..=i])
    };
    let fires = |i: usize| match rule {
        RunRule::Beyond3Sigma => z[i].abs() > 3.0,
        RunRule::TwoOfThreeBeyond2Sigma => m_of_n(i, 2, 3, 2.0),
        RunRule::FourOfFiveBeyond1Sigma => m_of_n(i, 4, 5, 1.0),
        RunRule::SameSide(len) => run(i, len, &|w| {
            w.iter().all(|&v| v > 0.0) || w.iter().all(|&v| v < 0.0)
        }),
        RunRule::Trend(len) => run(i, len, &|w| {
            w.windows(2).all(|p| p[1] > p[0]) || w.windows(2).all(|p| p[1] < p[0])
        }),
        RunRule::Alternating(len) => run(i, len, &|w| {
            let d: Vec<f64> = w.windows(2).map(|p| p[1] - p[0]).collect();
            // abs() > 0 is false for NaN, unlike != 0.
            d.iter().all(|v| v.abs() > 0.0) && d.windows(2).all(|p| (p[0] > 0.0) != (p[1] > 0.0))
        }),
        RunRule::WithinOneSigma(len) => run(i, len, &|w| w.iter().all(|v| v.abs() < 1.0)),
        RunRule::BeyondOneSigma(len) => run(i, len, &|w| w.iter().all(|v| v.abs() > 1.0)),
    };
    (0..z.len()).filter(|&i| fires(i)).collect()
}

/// Western Electric rules 1–4 ([`WESTERN_ELECTRIC`]): for each rule the indices at which it
/// fires.
pub fn western_electric(z: &[f64]) -> [Vec<usize>; 4] {
    WESTERN_ELECTRIC.map(|r| run_rule(z, r))
}

/// Nelson rules 1–8 ([`NELSON`]): for each rule the indices at which it fires.
pub fn nelson(z: &[f64]) -> [Vec<usize>; 8] {
    NELSON.map(|r| run_rule(z, r))
}

/// Specification limits for [`capability`]; at least one of `lsl`, `usl` is needed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpecLimits {
    /// Lower specification limit.
    pub lsl: Option<f64>,
    /// Upper specification limit.
    pub usl: Option<f64>,
    /// Target for Cpm; defaults to the midpoint of the limits when both are given.
    pub target: Option<f64>,
}

/// Process capability indices, as returned by [`capability`]. Indices that need a missing
/// specification limit (or target) are NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capability {
    /// Number of finite values used.
    pub n: usize,
    /// Sample mean.
    pub mean: f64,
    /// Within-subgroup sigma (as given, e.g. [`VariablesChart::sigma`]).
    pub sigma_within: f64,
    /// Overall sample standard deviation (`n − 1` denominator).
    pub sigma_overall: f64,
    /// `(USL − LSL) / (6 σ_within)`.
    pub cp: f64,
    /// `(x̄ − LSL) / (3 σ_within)`.
    pub cpl: f64,
    /// `(USL − x̄) / (3 σ_within)`.
    pub cpu: f64,
    /// `min(Cpl, Cpu)` over the given limits.
    pub cpk: f64,
    /// `(USL − LSL) / (6 σ_overall)`.
    pub pp: f64,
    /// `(x̄ − LSL) / (3 σ_overall)`.
    pub ppl: f64,
    /// `(USL − x̄) / (3 σ_overall)`.
    pub ppu: f64,
    /// `min(Ppl, Ppu)` over the given limits.
    pub ppk: f64,
    /// Target used for Cpm (NaN if none).
    pub target: f64,
    /// `min(USL − T, T − LSL) / (3 τ)` over the given limits, `τ = √(Σ(xᵢ − T)² / (n − 1))`
    /// (Minitab). For a centred target this is the Taguchi index `(USL − LSL) / (6 τ)`,
    /// `τ² = ((n − 1) s² + n (x̄ − T)²) / (n − 1)`.
    pub cpm: f64,
    /// Confidence level of the intervals.
    pub confidence: f64,
    /// Chi-square interval for Cp: `Cp √(χ²_{α/2, n−1} / (n − 1))` to
    /// `Cp √(χ²_{1−α/2, n−1} / (n − 1))`.
    pub cp_ci: (f64, f64),
    /// Bissell's normal approximation for Cpk:
    /// `Cpk ∓ z_{1−α/2} √(1/(9n) + Cpk² / (2(n − 1)))`.
    pub cpk_ci: (f64, f64),
}

/// Capability indices of `values` (non-finite values skipped, at least 2 needed) against
/// `spec`, with the within sigma from a control chart (`R̄/d2`, `S̄/c4` or `MR̄/d2`, see
/// [`VariablesChart::sigma`]) and intervals at the `confidence` level (e.g. 0.95).
pub fn capability(
    values: &[f64],
    sigma_within: f64,
    spec: &SpecLimits,
    confidence: f64,
) -> Result<Capability, StatsError> {
    check_alpha(1.0 - confidence)?;
    if !(sigma_within > 0.0 && sigma_within.is_finite()) {
        return Err(StatsError::InvalidParameter(format!(
            "within sigma must be positive, got {sigma_within}"
        )));
    }
    let (lsl, usl) = (spec.lsl, spec.usl);
    if lsl.is_none() && usl.is_none() {
        return Err(StatsError::InvalidParameter(
            "need a lower or an upper specification limit".into(),
        ));
    }
    if let (Some(l), Some(u)) = (lsl, usl)
        && l >= u
    {
        return Err(StatsError::InvalidParameter(format!(
            "lower specification limit {l} must be below the upper one {u}"
        )));
    }
    let x: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    let n = x.len();
    if n < 2 {
        return Err(StatsError::TooFewValues { needed: 2, got: n });
    }
    let nf = n as f64;
    let m = central_moments(&x);
    let mu = m.mean;
    let so = m.sd_sample(n);
    let nan = f64::NAN;
    let lo = |s: f64| lsl.map_or(nan, |l| (mu - l) / (3.0 * s));
    let hi = |s: f64| usl.map_or(nan, |u| (u - mu) / (3.0 * s));
    let both = |s: f64| match (lsl, usl) {
        (Some(l), Some(u)) => (u - l) / (6.0 * s),
        _ => nan,
    };
    let (cpl, cpu, ppl, ppu) = (lo(sigma_within), hi(sigma_within), lo(so), hi(so));
    // f64::min ignores NaN, so a one-sided spec gives its only index.
    let cpk = cpl.min(cpu);
    let ppk = ppl.min(ppu);
    let cp = both(sigma_within);

    let target = spec.target.unwrap_or(match (lsl, usl) {
        (Some(l), Some(u)) => (l + u) / 2.0,
        _ => nan,
    });
    let cpm = if target.is_finite() {
        let mut s = NeumaierSum::default();
        x.iter().for_each(|v| s.add((v - target) * (v - target)));
        let tau = (s.total() / (nf - 1.0)).sqrt();
        let lo = lsl.map_or(nan, |l| target - l);
        let hi = usl.map_or(nan, |u| u - target);
        lo.min(hi) / (3.0 * tau)
    } else {
        nan
    };

    let alpha = 1.0 - confidence;
    let df = nf - 1.0;
    let chi = ChiSquared::new(df).expect("positive degrees of freedom");
    let cp_ci = (
        cp * (chi.inverse_cdf(alpha / 2.0) / df).sqrt(),
        cp * (chi.inverse_cdf(1.0 - alpha / 2.0) / df).sqrt(),
    );
    let z = std_normal().inverse_cdf(1.0 - alpha / 2.0);
    let half = z * (1.0 / (9.0 * nf) + cpk * cpk / (2.0 * df)).sqrt();
    Ok(Capability {
        n,
        mean: mu,
        sigma_within,
        sigma_overall: so,
        cp,
        cpl,
        cpu,
        cpk,
        pp: both(so),
        ppl,
        ppu,
        ppk,
        target,
        cpm,
        confidence,
        cp_ci,
        cpk_ci: (cpk - half, cpk + half),
    })
}
