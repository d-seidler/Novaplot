//! ARIMA(p, d, q)(P, D, Q)ₛ models fitted by conditional sum of squares or exact Gaussian
//! likelihood (Kalman filter), following R `arima`.
//!
//! The model for the differenced series `wₜ = (1 − B)ᵈ (1 − Bˢ)ᴰ xₜ` is
//! `φ(B) Φ(Bˢ) (wₜ − μ) = θ(B) Θ(Bˢ) εₜ` with `φ(B) = 1 − φ₁B − …`, `θ(B) = 1 + θ₁B + …`
//! (R's sign convention) and `εₜ ~ N(0, σ²)`. The mean `μ` ("intercept") is only estimated
//! without differencing, as in R.
//!
//! - **CSS** minimises `½ ln(SSQ / ν)` where `SSQ = Σ eₜ²` over the residuals
//!   `eₜ = (wₜ − μ) − Σ φᵢ (wₜ₋ᵢ − μ) − Σ θⱼ eₜ₋ⱼ` for `t ≥ p + sP` (earlier residuals are 0)
//!   and `ν` is their count ([`arima_css`]).
//! - **ML** evaluates the exact likelihood with the Kalman filter on R's state-space form
//!   (`r = max(p, q + 1)`, stationary initial covariance), σ² concentrated out. The AR part is
//!   optimised in R's partial-autocorrelation parametrisation, which keeps it stationary.
//! - **Standard errors** come from the inverse of the numerical Hessian of `−log L` (with σ²
//!   concentrated out) in the original parameters, like R's `var.coef`.
//! - **AIC** `= −2 log L + 2(k + 1)` with k coefficients plus σ²; NaN for CSS, as R.
//! - **Forecasts** run the Kalman filter to the end of the data and predict the differenced
//!   series exactly; the original series is obtained by inverting the differencing, its
//!   variance from the forecast covariances of the differenced series.

use super::acf::diff;
use super::util::{hessian, invert, minimize_with_progress, qnorm};
use super::{Forecast, check_finite, check_level};
use crate::stats::StatsError;

/// Non-seasonal ARIMA order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ArimaOrder {
    /// AR order p.
    pub p: usize,
    /// Differencing order d.
    pub d: usize,
    /// MA order q.
    pub q: usize,
}

/// Seasonal ARIMA order `(P, D, Q)` with period s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeasonalOrder {
    /// Seasonal AR order P.
    pub p: usize,
    /// Seasonal differencing order D.
    pub d: usize,
    /// Seasonal MA order Q.
    pub q: usize,
    /// Period s (≥ 2).
    pub period: usize,
}

/// Estimation method of [`arima`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ArimaMethod {
    /// Conditional sum of squares.
    Css,
    /// Exact maximum likelihood (Kalman filter), started from zero coefficients.
    Ml,
    /// CSS for starting values, then exact ML (R's default).
    #[default]
    CssMl,
}

/// Options of [`arima`].
#[derive(Clone, Debug, PartialEq)]
pub struct ArimaOptions {
    /// Non-seasonal order.
    pub order: ArimaOrder,
    /// Seasonal order, if any.
    pub seasonal: Option<SeasonalOrder>,
    /// Whether to estimate a mean (intercept); ignored when the model differences, as R.
    pub include_mean: bool,
    /// Estimation method.
    pub method: ArimaMethod,
}

impl ArimaOptions {
    /// ARIMA(p, d, q) with mean (if d = 0), fitted by CSS-ML.
    pub fn new(p: usize, d: usize, q: usize) -> Self {
        Self {
            order: ArimaOrder { p, d, q },
            seasonal: None,
            include_mean: true,
            method: ArimaMethod::CssMl,
        }
    }
}

/// Parameter layout of a model.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spec {
    p: usize,
    q: usize,
    sp: usize,
    sq: usize,
    s: usize,
    d: usize,
    sd: usize,
    mean: bool,
}

impl Spec {
    fn new(opts: &ArimaOptions) -> Result<Self, StatsError> {
        let o = opts.order;
        let so = opts.seasonal.unwrap_or(SeasonalOrder {
            p: 0,
            d: 0,
            q: 0,
            period: 1,
        });
        if opts.seasonal.is_some() && so.period < 2 {
            return Err(StatsError::InvalidParameter(format!(
                "seasonal period must be at least 2, got {}",
                so.period
            )));
        }
        Ok(Self {
            p: o.p,
            q: o.q,
            sp: so.p,
            sq: so.q,
            s: so.period,
            d: o.d,
            sd: so.d,
            mean: opts.include_mean && o.d == 0 && so.d == 0,
        })
    }

    fn n_arma(&self) -> usize {
        self.p + self.q + self.sp + self.sq
    }

    fn n_coef(&self) -> usize {
        self.n_arma() + usize::from(self.mean)
    }

    /// Length of the expanded AR polynomial (CSS conditioning length).
    fn ncond(&self) -> usize {
        self.p + self.s * self.sp
    }

    fn mu(&self, coef: &[f64]) -> f64 {
        if self.mean { coef[self.n_arma()] } else { 0.0 }
    }

    /// Expanded `φ(B)Φ(Bˢ)` and `θ(B)Θ(Bˢ)` coefficients (R `ARIMA_transPars`).
    fn expand(&self, coef: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let (p, q, sp, sq, s) = (self.p, self.q, self.sp, self.sq, self.s);
        let ar = &coef[..p];
        let ma = &coef[p..p + q];
        let sar = &coef[p + q..p + q + sp];
        let sma = &coef[p + q + sp..p + q + sp + sq];
        let mut phi = vec![0.0; p + s * sp];
        let mut theta = vec![0.0; q + s * sq];
        phi[..p].copy_from_slice(ar);
        theta[..q].copy_from_slice(ma);
        for (j, &sa) in sar.iter().enumerate() {
            phi[(j + 1) * s - 1] += sa;
            for (i, &a) in ar.iter().enumerate() {
                phi[(j + 1) * s + i] -= a * sa;
            }
        }
        for (j, &sm) in sma.iter().enumerate() {
            theta[(j + 1) * s - 1] += sm;
            for (i, &m) in ma.iter().enumerate() {
                theta[(j + 1) * s + i] += m * sm;
            }
        }
        (phi, theta)
    }

    fn names(&self) -> Vec<String> {
        let mut v = Vec::new();
        v.extend((1..=self.p).map(|i| format!("ar{i}")));
        v.extend((1..=self.q).map(|i| format!("ma{i}")));
        v.extend((1..=self.sp).map(|i| format!("sar{i}")));
        v.extend((1..=self.sq).map(|i| format!("sma{i}")));
        if self.mean {
            v.push("intercept".into());
        }
        v
    }

    /// Optimiser parameters → coefficients (AR blocks via partial autocorrelations).
    fn transform(&self, raw: &[f64]) -> Vec<f64> {
        let mut c = raw.to_vec();
        let (p, q, sp) = (self.p, self.q, self.sp);
        c[..p].copy_from_slice(&partrans(&raw[..p]));
        c[p + q..p + q + sp].copy_from_slice(&partrans(&raw[p + q..p + q + sp]));
        c
    }

    /// Coefficients → optimiser parameters; `None` if an AR block is not stationary.
    fn inv_transform(&self, coef: &[f64]) -> Option<Vec<f64>> {
        let mut r = coef.to_vec();
        let (p, q, sp) = (self.p, self.q, self.sp);
        r[..p].copy_from_slice(&invpartrans(&coef[..p])?);
        r[p + q..p + q + sp].copy_from_slice(&invpartrans(&coef[p + q..p + q + sp])?);
        Some(r)
    }

    /// The differenced series.
    fn difference(&self, x: &[f64]) -> Vec<f64> {
        diff(&diff(x, 1, self.d), self.s, self.sd)
    }

    /// `δ` with `xₜ = Σ δᵢ xₜ₋ᵢ + wₜ`, from `(1 − B)ᵈ (1 − Bˢ)ᴰ`.
    fn delta(&self) -> Vec<f64> {
        let mut c = vec![1.0];
        let mut mul = |lag: usize| {
            let mut n = vec![0.0; c.len() + lag];
            for (i, &v) in c.iter().enumerate() {
                n[i] += v;
                n[i + lag] -= v;
            }
            c = n;
        };
        for _ in 0..self.d {
            mul(1);
        }
        for _ in 0..self.sd {
            mul(self.s);
        }
        c[1..].iter().map(|v| -v).collect()
    }
}

/// Partial autocorrelations `tanh(raw)` → AR coefficients (R `partrans`).
fn partrans(raw: &[f64]) -> Vec<f64> {
    let p = raw.len();
    let mut new: Vec<f64> = raw.iter().map(|v| v.tanh()).collect();
    let mut work = new.clone();
    for j in 1..p {
        let a = new[j];
        for k in 0..j {
            work[k] -= a * new[j - k - 1];
        }
        new[..j].copy_from_slice(&work[..j]);
    }
    new
}

/// AR coefficients → `atanh` of the partial autocorrelations (R `invpartrans`); `None` if
/// the AR polynomial is not stationary.
fn invpartrans(phi: &[f64]) -> Option<Vec<f64>> {
    let p = phi.len();
    let mut new = phi.to_vec();
    let mut work = new.clone();
    for j in (1..p).rev() {
        let a = new[j];
        if a.abs() >= 1.0 {
            return None;
        }
        for k in 0..j {
            work[k] = (new[k] + a * new[j - k - 1]) / (1.0 - a * a);
        }
        new[..j].copy_from_slice(&work[..j]);
    }
    new.iter()
        .map(|&v| (v.abs() < 1.0).then(|| v.atanh()))
        .collect()
}

/// Conditional sum of squares of `w − μ` for expanded `phi`, `theta`.
fn css_sums(w: &[f64], phi: &[f64], theta: &[f64], mu: f64) -> (f64, usize, Vec<f64>) {
    let ncond = phi.len();
    let n = w.len();
    let mut resid = vec![0.0; n];
    let (mut ssq, mut nu) = (0.0, 0);
    for l in ncond..n {
        let mut tmp = w[l] - mu;
        for (j, &ph) in phi.iter().enumerate() {
            tmp -= ph * (w[l - j - 1] - mu);
        }
        for (j, &th) in theta.iter().enumerate().take(l - ncond) {
            tmp -= th * resid[l - j - 1];
        }
        resid[l] = tmp;
        ssq += tmp * tmp;
        nu += 1;
    }
    (ssq, nu, resid)
}

/// Conditional sum of squares of a model at given coefficients, see [`arima_css`].
#[derive(Clone, Debug, PartialEq)]
pub struct CssValue {
    /// Sum of squared conditional residuals.
    pub ssq: f64,
    /// Number of residuals summed (`n − d − sD − p − sP`).
    pub nu: usize,
    /// Conditional residuals of the differenced series (zeros for the conditioning values).
    pub residuals: Vec<f64>,
}

/// Conditional residuals and their sum of squares for the model `opts` at the coefficients
/// `coef` (order ar, ma, sar, sma, intercept as in [`ArimaFit::coef`]). The CSS fit
/// minimises `ssq` (as `½ ln(ssq / ν)`).
pub fn arima_css(x: &[f64], opts: &ArimaOptions, coef: &[f64]) -> Result<CssValue, StatsError> {
    let spec = Spec::new(opts)?;
    if coef.len() != spec.n_coef() {
        return Err(StatsError::LengthMismatch {
            a: coef.len(),
            b: spec.n_coef(),
        });
    }
    let w = spec.difference(x);
    if w.len() <= spec.ncond() {
        return Err(StatsError::TooFewValues {
            needed: spec.ncond() + 1 + x.len() - w.len(),
            got: x.len(),
        });
    }
    let (phi, theta) = spec.expand(coef);
    let (ssq, nu, residuals) = css_sums(&w, &phi, &theta, spec.mu(coef));
    Ok(CssValue { ssq, nu, residuals })
}

/// State-space form of an ARMA model (R's `makeARIMA`): `αₜ = T αₜ₋₁ + R εₜ`, `wₜ = α₁,ₜ`.
struct SsModel {
    r: usize,
    /// First column of the companion matrix T (φ padded to r).
    phi: Vec<f64>,
    /// `R = (1, θ₁, …, θ_{r−1})`.
    rv: Vec<f64>,
}

impl SsModel {
    fn new(phi: &[f64], theta: &[f64]) -> Self {
        let r = phi.len().max(theta.len() + 1);
        let mut ph = vec![0.0; r];
        ph[..phi.len()].copy_from_slice(phi);
        let mut rv = vec![0.0; r];
        rv[0] = 1.0;
        rv[1..=theta.len()].copy_from_slice(theta);
        Self { r, phi: ph, rv }
    }

    /// `T x`.
    fn tx(&self, x: &[f64]) -> Vec<f64> {
        let r = self.r;
        (0..r)
            .map(|i| self.phi[i] * x[0] + if i + 1 < r { x[i + 1] } else { 0.0 })
            .collect()
    }

    /// `T P Tᵀ` (row-major r × r).
    fn tpt(&self, p: &[f64]) -> Vec<f64> {
        let r = self.r;
        // M = T P: row i = φᵢ P[0,·] + P[i+1,·].
        let mut m = vec![0.0; r * r];
        for i in 0..r {
            for j in 0..r {
                m[i * r + j] =
                    self.phi[i] * p[j] + if i + 1 < r { p[(i + 1) * r + j] } else { 0.0 };
            }
        }
        // M Tᵀ: entry (i, j) = φⱼ M[i,0] + M[i,j+1].
        let mut out = vec![0.0; r * r];
        for i in 0..r {
            for j in 0..r {
                out[i * r + j] =
                    self.phi[j] * m[i * r] + if j + 1 < r { m[i * r + j + 1] } else { 0.0 };
            }
        }
        out
    }

    /// `T P Tᵀ + R Rᵀ`.
    fn predict_cov(&self, p: &[f64]) -> Vec<f64> {
        let r = self.r;
        let mut out = self.tpt(p);
        for i in 0..r {
            for j in 0..r {
                out[i * r + j] += self.rv[i] * self.rv[j];
            }
        }
        out
    }

    /// Stationary state covariance `P = T P Tᵀ + R Rᵀ` (σ² = 1) by the doubling algorithm;
    /// `None` if the AR part is not stationary.
    fn stationary_cov(&self) -> Option<Vec<f64>> {
        let r = self.r;
        let mut p: Vec<f64> = (0..r * r)
            .map(|k| self.rv[k / r] * self.rv[k % r])
            .collect();
        // A = T as a dense matrix.
        let mut a = vec![0.0; r * r];
        for i in 0..r {
            a[i * r] += self.phi[i];
            if i + 1 < r {
                a[i * r + i + 1] += 1.0;
            }
        }
        let matmul = |x: &[f64], y: &[f64]| -> Vec<f64> {
            let mut z = vec![0.0; r * r];
            for i in 0..r {
                for k in 0..r {
                    let xik = x[i * r + k];
                    if xik != 0.0 {
                        for j in 0..r {
                            z[i * r + j] += xik * y[k * r + j];
                        }
                    }
                }
            }
            z
        };
        for _ in 0..100 {
            let ap = matmul(&a, &p);
            let mut apat = vec![0.0; r * r];
            for i in 0..r {
                for j in 0..r {
                    apat[i * r + j] = (0..r).map(|k| ap[i * r + k] * a[j * r + k]).sum();
                }
            }
            let big = p.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let inc = apat.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            for (pv, d) in p.iter_mut().zip(&apat) {
                *pv += d;
            }
            if !inc.is_finite() || !big.is_finite() || big > 1e12 {
                return None;
            }
            if inc <= 1e-16 * big {
                return Some(p);
            }
            a = matmul(&a, &a);
        }
        None
    }
}

/// Output of the Kalman filter.
struct KalmanOut {
    ssq: f64,
    sumlog: f64,
    nu: usize,
    /// Standardised innovations `vₜ / √Fₜ`.
    resid: Vec<f64>,
    /// Filtered state and covariance at the last observation.
    a: Vec<f64>,
    p: Vec<f64>,
}

/// Kalman filter of `y` (mean removed) through `m` from the stationary covariance `p0`
/// (R `ARIMA_Like`).
fn kalman(y: &[f64], m: &SsModel, p0: Vec<f64>) -> KalmanOut {
    let r = m.r;
    let mut a = vec![0.0; r];
    let mut p = p0;
    let (mut ssq, mut sumlog, mut nu) = (0.0, 0.0, 0);
    let mut resid = Vec::with_capacity(y.len());
    for (t, &yt) in y.iter().enumerate() {
        let (anew, pnew) = if t > 0 {
            (m.tx(&a), m.predict_cov(&p))
        } else {
            (a.clone(), p.clone())
        };
        let v = yt - anew[0];
        let f = pnew[0];
        if f < 1e4 {
            nu += 1;
            ssq += v * v / f;
            sumlog += f.ln();
        }
        resid.push(v / f.sqrt());
        a = (0..r).map(|i| anew[i] + pnew[i * r] * v / f).collect();
        p = (0..r * r)
            .map(|k| pnew[k] - pnew[(k / r) * r] * pnew[k % r] / f)
            .collect();
    }
    KalmanOut {
        ssq,
        sumlog,
        nu,
        resid,
        a,
        p,
    }
}

/// Concentrated ML objective `½ (ln(SSQ/ν) + Σ ln Fₜ / ν)` (R `armafn`) and filter output.
fn ml_objective(spec: &Spec, w: &[f64], coef: &[f64]) -> Option<(f64, KalmanOut)> {
    let (phi, theta) = spec.expand(coef);
    let mu = spec.mu(coef);
    let m = SsModel::new(&phi, &theta);
    let p0 = m.stationary_cov()?;
    let y: Vec<f64> = w.iter().map(|v| v - mu).collect();
    let out = kalman(&y, &m, p0);
    if out.nu == 0 || out.ssq <= 0.0 {
        return None;
    }
    let nu = out.nu as f64;
    let obj = 0.5 * ((out.ssq / nu).ln() + out.sumlog / nu);
    obj.is_finite().then_some((obj, out))
}

/// CSS objective `½ ln(SSQ / ν)`.
fn css_objective(spec: &Spec, w: &[f64], coef: &[f64]) -> f64 {
    let (phi, theta) = spec.expand(coef);
    let (ssq, nu, _) = css_sums(w, &phi, &theta, spec.mu(coef));
    0.5 * (ssq / nu as f64).ln()
}

/// A fitted ARIMA model, as returned by [`arima`].
#[derive(Clone, Debug, PartialEq)]
pub struct ArimaFit {
    /// Coefficients in the order ar1…, ma1…, sar1…, sma1…, intercept (R's order).
    pub coef: Vec<f64>,
    /// Names of the coefficients (`"ar1"`, `"ma1"`, `"sar1"`, `"sma1"`, `"intercept"`).
    pub names: Vec<String>,
    /// Standard errors of the coefficients (NaN if the Hessian is not positive definite).
    pub se: Vec<f64>,
    /// Covariance matrix of the coefficients (row-major k × k).
    pub cov: Vec<f64>,
    /// Innovation variance σ² (`SSQ / ν`).
    pub sigma2: f64,
    /// Gaussian log-likelihood (for CSS the CSS approximation, as R).
    pub loglik: f64,
    /// Akaike information criterion `−2 log L + 2(k + 1)`; NaN for CSS.
    pub aic: f64,
    /// Corrected AIC `AIC + 2(k + 1)(k + 2) / (n − k − 2)`; NaN for CSS.
    pub aicc: f64,
    /// Bayesian information criterion `−2 log L + (k + 1) ln n`; NaN for CSS.
    pub bic: f64,
    /// Number of observations after differencing.
    pub n_used: usize,
    /// Residuals aligned with the input (NaN for the values lost to differencing): the
    /// conditional residuals for CSS, the innovations `vₜ / √Fₜ` (in data units, since `Fₜ`
    /// is relative to σ²) for ML, as R.
    pub residuals: Vec<f64>,
    /// Estimation method used.
    pub method: ArimaMethod,
    x: Vec<f64>,
    spec: Spec,
}

/// `true` if all roots of `1 + c₁z + … + cₙzⁿ` lie outside the unit circle by more than
/// `tol` (in the reflection coefficients): the Schur–Cohn step-down recursion, whose
/// reflection coefficients all have |k| < 1 exactly when the polynomial has no root on or
/// inside the unit circle.
pub fn roots_outside_unit_circle(c: &[f64], tol: f64) -> bool {
    let mut a: Vec<f64> = c.to_vec();
    while let Some(&k) = a.last() {
        if !k.is_finite() || k.abs() >= 1.0 - tol {
            return false;
        }
        let n = a.len();
        let d = 1.0 - k * k;
        let next: Vec<f64> = (0..n - 1).map(|i| (a[i] - k * a[n - 2 - i]) / d).collect();
        a = next;
    }
    true
}

impl ArimaFit {
    /// Non-seasonal AR coefficients φ₁…φₚ.
    pub fn ar(&self) -> &[f64] {
        &self.coef[..self.spec.p]
    }

    /// Non-seasonal MA coefficients θ₁…θ_q.
    pub fn ma(&self) -> &[f64] {
        let s = self.spec;
        &self.coef[s.p..s.p + s.q]
    }

    /// Seasonal AR coefficients.
    pub fn sar(&self) -> &[f64] {
        let s = self.spec;
        &self.coef[s.p + s.q..s.p + s.q + s.sp]
    }

    /// Seasonal MA coefficients.
    pub fn sma(&self) -> &[f64] {
        let s = self.spec;
        &self.coef[s.p + s.q + s.sp..s.n_arma()]
    }

    /// `true` if the fit lies on (or beyond) the edge of the stationary and invertible region:
    /// one of the AR, MA, seasonal AR or seasonal MA polynomials has a root within `tol` of the
    /// unit circle or inside it (e.g. φ₁ ≈ 1, θ₁ ≈ −1, or AR and MA terms that cancel). Standard
    /// errors and tests of such a fit are not meaningful.
    pub fn on_boundary(&self, tol: f64) -> bool {
        let ar = |c: &[f64]| c.iter().map(|v| -v).collect::<Vec<_>>();
        [
            ar(self.ar()),
            self.ma().to_vec(),
            ar(self.sar()),
            self.sma().to_vec(),
        ]
        .iter()
        .any(|c| !roots_outside_unit_circle(c, tol))
    }

    /// Estimated mean ("intercept"), if the model has one.
    pub fn intercept(&self) -> Option<f64> {
        self.spec.mean.then(|| self.coef[self.spec.n_arma()])
    }

    /// Forecasts `h` steps ahead with prediction intervals at `level` (e.g. 0.95), as R
    /// `predict.Arima`.
    pub fn forecast(&self, h: usize, level: f64) -> Result<Forecast, StatsError> {
        check_level(level)?;
        let spec = &self.spec;
        let (phi, theta) = spec.expand(&self.coef);
        let mu = spec.mu(&self.coef);
        let m = SsModel::new(&phi, &theta);
        let p0 = m.stationary_cov().ok_or_else(|| {
            StatsError::InvalidParameter("AR part of the fitted model is not stationary".into())
        })?;
        let w = spec.difference(&self.x);
        let y: Vec<f64> = w.iter().map(|v| v - mu).collect();
        let out = kalman(&y, &m, p0);
        let r = m.r;
        let (mut a, mut p) = (out.a, out.p);
        let mut wf = Vec::with_capacity(h);
        let mut cols = Vec::with_capacity(h);
        for _ in 0..h {
            a = m.tx(&a);
            p = m.predict_cov(&p);
            wf.push(a[0] + mu);
            cols.push((0..r).map(|i| p[i * r]).collect::<Vec<f64>>());
        }
        // c[i][j] = Cov(w_{n+i}, w_{n+j}) / σ² for j ≥ i.
        let mut c = vec![0.0; h * h];
        for i in 0..h {
            let mut u = cols[i].clone();
            for j in i..h {
                c[i * h + j] = u[0];
                c[j * h + i] = u[0];
                u = m.tx(&u);
            }
        }
        let delta = spec.delta();
        let mut xi = vec![1.0; h.max(1)];
        for j in 1..h {
            xi[j] = (1..=j.min(delta.len()))
                .map(|k| delta[k - 1] * xi[j - k])
                .sum();
        }
        let mut ext = self.x.clone();
        let n = ext.len();
        let z = qnorm(0.5 + level / 2.0);
        let mut fc = Forecast {
            mean: Vec::with_capacity(h),
            se: Vec::with_capacity(h),
            lower: Vec::with_capacity(h),
            upper: Vec::with_capacity(h),
            level,
        };
        for k in 0..h {
            let mut yhat = wf[k];
            for (i, &dl) in delta.iter().enumerate() {
                yhat += dl * ext[n + k - i - 1];
            }
            ext.push(yhat);
            let mut var = 0.0;
            for i in 0..=k {
                for j in 0..=k {
                    var += xi[k - i] * xi[k - j] * c[i * h + j];
                }
            }
            let se = (self.sigma2 * var).sqrt();
            fc.mean.push(yhat);
            fc.se.push(se);
            fc.lower.push(yhat - z * se);
            fc.upper.push(yhat + z * se);
        }
        Ok(fc)
    }
}

/// Fits an ARIMA model to `x` (R `arima`). See the module docs for the definitions.
pub fn arima(x: &[f64], opts: &ArimaOptions) -> Result<ArimaFit, StatsError> {
    arima_with_progress(x, opts, None)
}

/// Runs [`arima`] with progress and cancellation at each optimiser iteration.
pub fn arima_with_progress(
    x: &[f64],
    opts: &ArimaOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<ArimaFit, StatsError> {
    crate::checkpoint(progress, 0.0, StatsError::Cancelled)?;
    check_finite(x, 3)?;
    let spec = Spec::new(opts)?;
    let w = spec.difference(x);
    let k = spec.n_coef();
    let needed_w = spec.ncond() + k + 2;
    if w.len() < needed_w {
        return Err(StatsError::TooFewValues {
            needed: needed_w + x.len() - w.len(),
            got: x.len(),
        });
    }
    let n_used = w.len();
    let nf = n_used as f64;
    let w_mean = w.iter().sum::<f64>() / nf;
    let w_sd = (w.iter().map(|v| (v - w_mean).powi(2)).sum::<f64>() / nf).sqrt();
    if w_sd == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let mut init = vec![0.0; k];
    let mut step = vec![0.1; k];
    if spec.mean {
        init[spec.n_arma()] = w_mean;
        step[spec.n_arma()] = 0.1 * w_sd;
    }
    let mut coef = init.clone();
    let css_share = match opts.method {
        ArimaMethod::Css => 1.0,
        ArimaMethod::CssMl => 0.5,
        ArimaMethod::Ml => 0.0,
    };
    if opts.method != ArimaMethod::Ml {
        let mut f = |c: &[f64]| css_objective(&spec, &w, c);
        coef = minimize_with_progress(&mut f, &init, &step, &|v| {
            crate::checkpoint(progress, css_share * v, StatsError::Cancelled)
        })?
        .0;
    }
    let ln2pi = (2.0 * std::f64::consts::PI).ln();
    let (sigma2, loglik, resid_w, hess);
    if opts.method == ArimaMethod::Css {
        let (phi, theta) = spec.expand(&coef);
        let (ssq, nu, res) = css_sums(&w, &phi, &theta, spec.mu(&coef));
        sigma2 = ssq / nu as f64;
        let value = 0.5 * sigma2.ln();
        loglik = -0.5 * (2.0 * nf * value + nf + nf * ln2pi);
        resid_w = res;
        let mut f = |c: &[f64]| nf * css_objective(&spec, &w, c);
        hess = hessian(&mut f, &coef);
    } else {
        let start = spec.inv_transform(&coef).unwrap_or_else(|| {
            let mut c = coef.clone();
            c[..spec.p].fill(0.0);
            c[spec.p + spec.q..spec.p + spec.q + spec.sp].fill(0.0);
            spec.inv_transform(&c).unwrap_or(init.clone())
        });
        let mut f = |raw: &[f64]| {
            ml_objective(&spec, &w, &spec.transform(raw)).map_or(f64::INFINITY, |v| v.0)
        };
        let (raw, _) = minimize_with_progress(&mut f, &start, &step, &|v| {
            crate::checkpoint(
                progress,
                css_share + (1.0 - css_share) * v,
                StatsError::Cancelled,
            )
        })?;
        coef = spec.transform(&raw);
        let (value, out) = ml_objective(&spec, &w, &coef).ok_or_else(|| {
            StatsError::NoConvergence("ARIMA likelihood could not be evaluated".into())
        })?;
        sigma2 = out.ssq / out.nu as f64;
        loglik = -0.5 * (2.0 * nf * value + nf + nf * ln2pi);
        resid_w = out.resid;
        let mut f = |c: &[f64]| ml_objective(&spec, &w, c).map_or(f64::NAN, |v| nf * v.0);
        hess = hessian(&mut f, &coef);
    }
    let cov = if k > 0 && hess.iter().all(|v| v.is_finite()) {
        invert(&hess, k).unwrap_or_else(|| vec![f64::NAN; k * k])
    } else {
        vec![f64::NAN; k * k]
    };
    let se = (0..k)
        .map(|i| {
            let v = cov[i * k + i];
            if v > 0.0 { v.sqrt() } else { f64::NAN }
        })
        .collect();
    let npar = (k + 1) as f64;
    let (aic, aicc, bic) = if opts.method == ArimaMethod::Css {
        (f64::NAN, f64::NAN, f64::NAN)
    } else {
        let aic = -2.0 * loglik + 2.0 * npar;
        (
            aic,
            aic + 2.0 * npar * (npar + 1.0) / (nf - npar - 1.0),
            -2.0 * loglik + npar * nf.ln(),
        )
    };
    let mut residuals = vec![f64::NAN; x.len() - n_used];
    residuals.extend(resid_w);
    crate::checkpoint(progress, 1.0, StatsError::Cancelled)?;
    Ok(ArimaFit {
        coef,
        names: spec.names(),
        se,
        cov,
        sigma2,
        loglik,
        aic,
        aicc,
        bic,
        n_used,
        residuals,
        method: opts.method,
        x: x.to_vec(),
        spec,
    })
}

#[cfg(test)]
mod boundary_tests {
    use super::roots_outside_unit_circle as ok;

    /// Reference cases with known roots.
    #[test]
    fn unit_circle_test_matches_known_roots() {
        // AR(1) 1 − φz: root 1/φ.
        assert!(ok(&[-0.5], 1e-3));
        assert!(!ok(&[-0.9999], 1e-3));
        assert!(!ok(&[-1.2], 1e-3));
        // MA(1) 1 + θz with θ = −1.000003 (non-invertible), θ = 0.4 fine.
        assert!(!ok(&[-1.000_003], 1e-3));
        assert!(ok(&[0.4], 1e-3));
        // AR(2) 1 − 0.5z − 0.3z² (roots ≈ 1.17, −2.84): stationary.
        assert!(ok(&[-0.5, -0.3], 1e-3));
        // 1 − 1.2z + 0.2z² = (1 − z)(1 − 0.2z): a unit root.
        assert!(!ok(&[-1.2, 0.2], 1e-3));
        // 1 + 0.25z² (roots ±2i): fine; empty polynomial: fine.
        assert!(ok(&[0.0, 0.25], 1e-3));
        assert!(ok(&[], 1e-3));
    }
}
