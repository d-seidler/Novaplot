//! Orthogonal distance regression (FIT-03 with X errors, WP-303).
//!
//! [`odr`] fits an explicit model `y = f(x; p)` when both x and y carry errors. Following
//! ODRPACK (Boggs, Byrd & Schnabel 1987), it minimises
//!
//! ```text
//! S(p, δ) = Σᵢ [ (f(xᵢ + δᵢ; p) − yᵢ)² / σyᵢ² + δᵢ² / σxᵢ² ]
//! ```
//!
//! jointly over the parameters `p` and one x correction `δᵢ` per point with a
//! Levenberg–Marquardt iteration. The augmented Jacobian has the block structure
//! `[A D; 0 E]` with diagonal `D = ∂f/∂x / σy` and `E = 1/σx`, so the δ block of the damped
//! normal equations is diagonal: it is eliminated point by point and only a `k × k` system
//! for the `k` free parameters is solved (ODRPACK's structured step). The cost per iteration
//! is `O(n k²)`, as for an ordinary fit.
//!
//! # Conventions
//!
//! - σx = 0 means "x is exact" for that point (δ stays 0); σx → 0 for all points reduces to
//!   the ordinary weighted fit of [`fit`](super::fit). Missing σx or σy are taken as 1.
//! - Points with a non-finite x or y, or a NaN σ, are skipped. A negative σ, σy = 0 or an
//!   infinite σ is an error.
//! - **Covariance** (ODRPACK): the inverse of the Gauss–Newton matrix with the δ eliminated,
//!   `(Σᵢ gᵢ gᵢᵀ / (σyᵢ² + f'ᵢ² σxᵢ²))⁻¹` with `gᵢ = ∂f/∂p` and `f'ᵢ = ∂f/∂x` at `xᵢ + δᵢ`.
//!   With [`ErrorScaling::Auto`] it is scaled by the residual variance `S / dof` when no σ are
//!   given and left unscaled when σx or σy are given (absolute errors, as in `fit`).
//! - **Bounds** are enforced by projecting each trial step onto the box. A parameter that
//!   ends on a bound is reported in [`OdrResult::at_bound`] and treated as fixed for the
//!   covariance and the degrees of freedom. Fixed parameters are honoured.

use super::{ErrorScaling, FitError, ParamSpec, Status, covariance};

/// An explicit model `y = f(x; p)` that can be evaluated at arbitrary x, as ODR needs.
///
/// The model must act pointwise: value `i` depends only on `x[i]`. The built-in library
/// functions ([`FitFunction`](crate::library::FitFunction)) implement it; [`FnModel`] wraps
/// a closure.
pub trait OdrModel {
    /// Number of parameters.
    fn n_params(&self) -> usize;
    /// Model values `f(x[i]; p)` written to `out` (same length as `x`).
    fn eval(&self, x: &[f64], p: &[f64], out: &mut [f64]);
    /// Parameter Jacobian `∂f(x[i])/∂p_j`, row-major `x.len() × n_params`. Return false if
    /// not available; central differences are used then.
    fn jacobian(&self, x: &[f64], p: &[f64], jac: &mut [f64]) -> bool {
        let _ = (x, p, jac);
        false
    }
    /// Slopes `∂f/∂x` at every `x[i]`. Return false if not available; central differences are
    /// used then.
    fn x_derivative(&self, x: &[f64], p: &[f64], out: &mut [f64]) -> bool {
        let _ = (x, p, out);
        false
    }
}

impl OdrModel for crate::library::FitFunction {
    fn n_params(&self) -> usize {
        self.params.len()
    }

    fn eval(&self, x: &[f64], p: &[f64], out: &mut [f64]) {
        for (o, &x) in out.iter_mut().zip(x) {
            *o = crate::library::FitFunction::eval(self, x, p);
        }
    }

    fn jacobian(&self, x: &[f64], p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.params.len();
        for (row, &x) in jac.chunks_mut(np).zip(x) {
            self.gradient(x, p, row);
        }
        true
    }
}

/// A closure `f(x, p)` as an [`OdrModel`] (derivatives by central differences).
pub struct FnModel<F> {
    n_params: usize,
    f: F,
}

impl<F: Fn(f64, &[f64]) -> f64> FnModel<F> {
    /// The model `f(x, p)` with `n_params` parameters.
    pub fn new(n_params: usize, f: F) -> Self {
        Self { n_params, f }
    }
}

impl<F: Fn(f64, &[f64]) -> f64> OdrModel for FnModel<F> {
    fn n_params(&self) -> usize {
        self.n_params
    }

    fn eval(&self, x: &[f64], p: &[f64], out: &mut [f64]) {
        for (o, &x) in out.iter_mut().zip(x) {
            *o = (self.f)(x, p);
        }
    }
}

/// Data with errors in both coordinates. Missing σ are taken as 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct OdrData<'a> {
    /// Observed x.
    pub x: &'a [f64],
    /// Observed y.
    pub y: &'a [f64],
    /// Standard errors of x (0 = exact), or `None` for all 1.
    pub sigma_x: Option<&'a [f64]>,
    /// Standard errors of y, or `None` for all 1.
    pub sigma_y: Option<&'a [f64]>,
}

impl OdrData<'_> {
    /// Whether the caller gave absolute errors (σx or σy).
    pub(crate) fn has_sigma(&self) -> bool {
        self.sigma_x.is_some() || self.sigma_y.is_some()
    }

    /// Checks the lengths and returns, per point, `Some((σx, σy))` if it takes part in the fit.
    pub(crate) fn sigmas(&self, allow_zero_y: bool) -> Result<Vec<Option<(f64, f64)>>, FitError> {
        let n = self.x.len();
        super::check_len("y", n, self.y.len())?;
        if let Some(s) = self.sigma_x {
            super::check_len("sigma_x", n, s.len())?;
        }
        if let Some(s) = self.sigma_y {
            super::check_len("sigma_y", n, s.len())?;
        }
        (0..n)
            .map(|i| {
                let sx = self.sigma_x.map_or(1.0, |s| s[i]);
                let sy = self.sigma_y.map_or(1.0, |s| s[i]);
                if sx.is_nan() || sy.is_nan() || !self.x[i].is_finite() || !self.y[i].is_finite() {
                    return Ok(None);
                }
                let bad_y = if allow_zero_y { sy < 0.0 } else { sy <= 0.0 };
                if sx < 0.0 || bad_y || sx.is_infinite() || sy.is_infinite() {
                    return Err(FitError::InvalidWeight { index: i });
                }
                if sx == 0.0 && sy == 0.0 {
                    return Err(FitError::InvalidWeight { index: i });
                }
                Ok(Some((sx, sy)))
            })
            .collect()
    }
}

/// Options for [`odr`].
#[derive(Clone, Debug, PartialEq)]
pub struct OdrOptions {
    /// Maximum number of iterations (Jacobian evaluations).
    pub max_iterations: usize,
    /// Stop when the relative reduction of S in an accepted step is at most `ftol`.
    pub ftol: f64,
    /// Stop when the scaled step is at most `xtol` times the scaled norm of (p, δ).
    pub xtol: f64,
    /// Covariance scaling, see the module documentation.
    pub error_scaling: ErrorScaling,
    /// Relative singular-value threshold for rank loss in the covariance (as in `fit`).
    pub rank_tolerance: f64,
    /// Relative tolerance for reporting a parameter as stuck on a bound.
    pub bound_tolerance: f64,
}

impl Default for OdrOptions {
    fn default() -> Self {
        Self {
            max_iterations: 500,
            ftol: 1e-15,
            xtol: 1e-15,
            error_scaling: ErrorScaling::Auto,
            rank_tolerance: 1e-9,
            bound_tolerance: 1e-6,
        }
    }
}

/// Result of [`odr`]. Matrices are `p × p` row-major over all parameters; per-point vectors
/// have one entry per input point (NaN for skipped points).
#[derive(Clone, Debug, PartialEq)]
pub struct OdrResult {
    /// Fitted parameters.
    pub params: Vec<f64>,
    /// Standard errors (0 for fixed and at-bound parameters).
    pub std_errors: Vec<f64>,
    /// Parameter covariance.
    pub covariance: Vec<f64>,
    /// Correlation matrix.
    pub correlation: Vec<f64>,
    /// x corrections δᵢ (the fitted point is at `xᵢ + δᵢ`).
    pub delta: Vec<f64>,
    /// y corrections εᵢ = f(xᵢ + δᵢ) − yᵢ.
    pub epsilon: Vec<f64>,
    /// Weighted sum of squares S = Σ (εᵢ²/σyᵢ² + δᵢ²/σxᵢ²).
    pub chi2: f64,
    /// S / dof (NaN if dof = 0).
    pub reduced_chi2: f64,
    /// Used points − estimated parameters.
    pub dof: usize,
    /// Number of points used.
    pub n_used: usize,
    /// Numerical rank of the eliminated Jacobian.
    pub rank: usize,
    /// Iterations.
    pub iterations: usize,
    /// Model evaluations (including finite differences).
    pub evaluations: usize,
    /// Why the iteration stopped.
    pub status: Status,
    /// Parameters fixed by the caller.
    pub fixed: Vec<bool>,
    /// Parameters that ended on a bound.
    pub at_bound: Vec<bool>,
    /// Factor the covariance was scaled by (S/dof or 1).
    pub noise_variance: f64,
}

/// Fits `model` to data with errors in x and y by orthogonal distance regression.
///
/// See the module documentation for the method and conventions.
pub fn odr(
    model: &dyn OdrModel,
    data: &OdrData,
    params: &[ParamSpec],
    opts: &OdrOptions,
) -> Result<OdrResult, FitError> {
    odr_with_progress(model, data, params, opts, None)
}

/// Runs [`odr`] with progress and cancellation at each structured LM iteration.
pub fn odr_with_progress(
    model: &dyn OdrModel,
    data: &OdrData,
    params: &[ParamSpec],
    opts: &OdrOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<OdrResult, FitError> {
    crate::checkpoint(progress, 0.0, FitError::Cancelled)?;
    let np = model.n_params();
    super::check_len("params", np, params.len())?;
    let sig = data.sigmas(false)?;
    let used: Vec<usize> = (0..sig.len()).filter(|&i| sig[i].is_some()).collect();
    let n = used.len();
    let x: Vec<f64> = used.iter().map(|&i| data.x[i]).collect();
    let y: Vec<f64> = used.iter().map(|&i| data.y[i]).collect();
    let sy: Vec<f64> = used.iter().map(|&i| sig[i].map_or(1.0, |s| s.1)).collect();
    // e = 1/σx; 0 marks an exact x (δ fixed at 0).
    let e: Vec<f64> = used
        .iter()
        .map(|&i| sig[i].map_or(0.0, |s| if s.0 > 0.0 { 1.0 / s.0 } else { 0.0 }))
        .collect();
    let exact_x: Vec<bool> = e.iter().map(|&e| e == 0.0).collect();

    let mut p = Vec::with_capacity(np);
    let mut free = Vec::new();
    for (j, s) in params.iter().enumerate() {
        let bad = |b: Option<f64>| b.is_some_and(f64::is_nan);
        if bad(s.lower)
            || bad(s.upper)
            || matches!((s.lower, s.upper), (Some(l), Some(u)) if l >= u)
        {
            return Err(FitError::InvalidBounds { param: j });
        }
        p.push(clip(s.initial, s));
        if !s.fixed {
            free.push(j);
        }
    }
    if n < free.len() {
        return Err(FitError::NotEnoughData {
            points: n,
            params: free.len(),
        });
    }
    let k = free.len();
    let x_scale = {
        let m = x.iter().map(|v| v.abs()).sum::<f64>() / n.max(1) as f64;
        if m > 0.0 { m } else { 1.0 }
    };
    let mut ev = Evaluator {
        model,
        np,
        x_scale,
        evals: 0,
    };

    let mut delta = vec![0.0; n];
    let mut xs = x.clone();
    let mut f = vec![0.0; n];
    ev.eval(&xs, &p, &mut f);
    let cost = |f: &[f64], delta: &[f64]| -> f64 {
        (0..n)
            .map(|i| ((f[i] - y[i]) / sy[i]).powi(2) + (delta[i] * e[i]).powi(2))
            .sum()
    };
    let mut s = cost(&f, &delta);
    if !s.is_finite() {
        return Err(FitError::NonFiniteStart);
    }

    let mut status = if k == 0 || n == 0 {
        Status::NoFreeParameters
    } else {
        Status::MaxIterations
    };
    let mut iterations = 0;
    let mut jac = vec![0.0; n * np];
    let mut fx = vec![0.0; n];
    if status == Status::MaxIterations {
        let mut lambda = 1e-3;
        let mut nu = 2.0;
        let mut dp_scale = vec![0.0_f64; k];
        let mut dd_scale = vec![0.0_f64; n];
        let mut a = vec![0.0; n * k];
        let (mut d, mut ry, mut gd) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let (mut step_p, mut step_d) = (vec![0.0; k], vec![0.0; n]);
        'outer: while iterations < opts.max_iterations {
            crate::checkpoint(
                progress,
                iterations as f64 / opts.max_iterations as f64,
                FitError::Cancelled,
            )?;
            iterations += 1;
            if s == 0.0 {
                status = Status::Gtol;
                break;
            }
            ev.jacobian(&xs, &p, &mut jac);
            ev.x_derivative(&xs, &p, &mut fx);
            let mut gp = vec![0.0; k];
            for i in 0..n {
                for (c, &j) in free.iter().enumerate() {
                    a[i * k + c] = jac[i * np + j] / sy[i];
                }
                d[i] = fx[i] / sy[i];
                ry[i] = (f[i] - y[i]) / sy[i];
                gd[i] = d[i] * ry[i] + e[i] * (delta[i] * e[i]);
                for c in 0..k {
                    gp[c] += a[i * k + c] * ry[i];
                    dp_scale[c] = dp_scale[c].max(a[i * k + c].powi(2));
                }
                dd_scale[i] = dd_scale[i].max(d[i] * d[i] + e[i] * e[i]);
            }
            for c in 0..k {
                let col: f64 = (0..n).map(|i| a[i * k + c].powi(2)).sum();
                dp_scale[c] = dp_scale[c].max(col);
                if dp_scale[c] == 0.0 {
                    dp_scale[c] = 1.0;
                }
            }
            if !a.iter().chain(&d).all(|v| v.is_finite()) {
                status = Status::NonFiniteJacobian;
                break;
            }
            loop {
                // Damped structured normal equations; the δ block is eliminated.
                let mut m = vec![0.0; k * k];
                let mut rhs: Vec<f64> = gp.iter().map(|g| -g).collect();
                for i in 0..n {
                    let ai = &a[i * k..(i + 1) * k];
                    let (w, h) = if exact_x[i] {
                        (1.0, 0.0)
                    } else {
                        let c = d[i] * d[i] + e[i] * e[i] + lambda * dd_scale[i];
                        ((e[i] * e[i] + lambda * dd_scale[i]) / c, d[i] / c)
                    };
                    for r in 0..k {
                        rhs[r] += h * ai[r] * gd[i];
                        for q in 0..=r {
                            m[r * k + q] += w * ai[r] * ai[q];
                        }
                    }
                }
                for c in 0..k {
                    m[c * k + c] += lambda * dp_scale[c];
                }
                if !solve_spd(&mut m, &mut rhs, k) {
                    lambda *= nu;
                    nu *= 2.0;
                    if lambda > 1e20 {
                        status = Status::XtolTooSmall;
                        break 'outer;
                    }
                    continue;
                }
                // Trial point, projected onto the bounds.
                let mut p_new = p.clone();
                for (c, &j) in free.iter().enumerate() {
                    p_new[j] = clip(p[j] + rhs[c], &params[j]);
                    step_p[c] = p_new[j] - p[j];
                }
                for i in 0..n {
                    step_d[i] = if exact_x[i] {
                        0.0
                    } else {
                        let ad: f64 = (0..k).map(|c| a[i * k + c] * step_p[c]).sum();
                        let c = d[i] * d[i] + e[i] * e[i] + lambda * dd_scale[i];
                        -(gd[i] + d[i] * ad) / c
                    };
                }
                // Predicted cost of the linearised model.
                let mut s_lin = 0.0;
                for i in 0..n {
                    let ad: f64 = (0..k).map(|c| a[i * k + c] * step_p[c]).sum();
                    s_lin += (ry[i] + ad + d[i] * step_d[i]).powi(2)
                        + (e[i] * (delta[i] + step_d[i])).powi(2);
                }
                let pred = s - s_lin;
                let delta_new: Vec<f64> = (0..n).map(|i| delta[i] + step_d[i]).collect();
                let xs_new: Vec<f64> = (0..n).map(|i| x[i] + delta_new[i]).collect();
                let mut f_new = vec![0.0; n];
                ev.eval(&xs_new, &p_new, &mut f_new);
                let s_new = cost(&f_new, &delta_new);
                // Scaled step and position norms for the xtol test.
                let mut step2 = 0.0;
                let mut pos2 = 0.0;
                for (c, &j) in free.iter().enumerate() {
                    step2 += dp_scale[c] * step_p[c].powi(2);
                    pos2 += dp_scale[c] * p_new[j].powi(2);
                }
                for i in 0..n {
                    step2 += dd_scale[i] * step_d[i].powi(2);
                    pos2 += dd_scale[i] * delta_new[i].powi(2);
                }
                let small_step = step2.sqrt() <= opts.xtol * pos2.sqrt();
                if s_new.is_finite() && s_new < s {
                    let rho = if pred > 0.0 { (s - s_new) / pred } else { 1.0 };
                    lambda *= (1.0 - (2.0 * rho - 1.0).powi(3)).max(1.0 / 3.0);
                    nu = 2.0;
                    let reduction = s - s_new;
                    p = p_new;
                    delta = delta_new;
                    xs = xs_new;
                    f = f_new;
                    s = s_new;
                    let s_old = s + reduction;
                    let small_f = reduction <= opts.ftol * s_old && pred <= opts.ftol * s_old;
                    status = match (small_f, small_step) {
                        (true, true) => Status::FtolAndXtol,
                        (true, false) => Status::Ftol,
                        (false, true) => Status::Xtol,
                        _ => continue 'outer,
                    };
                    break 'outer;
                }
                // Rejected: nothing more to gain or the step vanished.
                if pred <= f64::EPSILON * s || small_step {
                    status = Status::FtolTooSmall;
                    break 'outer;
                }
                lambda *= nu;
                nu *= 2.0;
                if lambda > 1e20 {
                    status = Status::XtolTooSmall;
                    break 'outer;
                }
            }
        }
    }

    // Parameters on a bound.
    let mut at_bound = vec![false; np];
    for &j in &free {
        let spec = &params[j];
        let tol = |b: f64| opts.bound_tolerance * b.abs().max(1.0);
        if let Some(l) = spec.lower.filter(|&l| p[j] - l <= tol(l)) {
            p[j] = l;
            at_bound[j] = true;
        } else if let Some(u) = spec.upper.filter(|&u| u - p[j] <= tol(u)) {
            p[j] = u;
            at_bound[j] = true;
        }
    }
    let fixed: Vec<bool> = params.iter().map(|s| s.fixed).collect();
    let estimated: Vec<usize> = (0..np).filter(|&j| !fixed[j] && !at_bound[j]).collect();
    let ke = estimated.len();

    // Final statistics and covariance at the solution.
    ev.eval(&xs, &p, &mut f);
    let s = cost(&f, &delta);
    let dof = n - ke;
    let reduced_chi2 = if dof > 0 { s / dof as f64 } else { f64::NAN };
    let scale = match opts.error_scaling {
        ErrorScaling::Never => 1.0,
        ErrorScaling::Auto if data.has_sigma() => 1.0,
        _ => reduced_chi2,
    };
    let mut jt = vec![0.0; n * ke];
    if ke > 0 && n > 0 {
        ev.jacobian(&xs, &p, &mut jac);
        ev.x_derivative(&xs, &p, &mut fx);
        for i in 0..n {
            // Row of the eliminated Jacobian: gᵢ / √(σy² + f'² σx²).
            let var = if exact_x[i] {
                sy[i] * sy[i]
            } else {
                sy[i] * sy[i] + (fx[i] / e[i]).powi(2)
            };
            let w = var.sqrt().recip();
            for (c, &j) in estimated.iter().enumerate() {
                jt[i + c * n] = w * jac[i * np + j];
            }
        }
    }
    let cov = covariance::pseudo_inverse_normal(&jt, n, ke, opts.rank_tolerance)?;
    let mut covariance = vec![0.0; np * np];
    let mut std_errors = vec![0.0; np];
    for (a, &ja) in estimated.iter().enumerate() {
        for (b, &jb) in estimated.iter().enumerate() {
            covariance[ja * np + jb] = scale * cov.matrix[a * ke + b];
        }
        std_errors[ja] = covariance[ja * np + ja].max(0.0).sqrt();
    }
    let correlation = correlation(&covariance, &std_errors, &estimated, np);

    let mut delta_out = vec![f64::NAN; data.x.len()];
    let mut eps_out = vec![f64::NAN; data.x.len()];
    for (r, &i) in used.iter().enumerate() {
        delta_out[i] = delta[r];
        eps_out[i] = f[r] - y[r];
    }
    crate::checkpoint(progress, 1.0, FitError::Cancelled)?;
    Ok(OdrResult {
        params: p,
        std_errors,
        covariance,
        correlation,
        delta: delta_out,
        epsilon: eps_out,
        chi2: s,
        reduced_chi2,
        dof,
        n_used: n,
        rank: cov.rank,
        iterations,
        evaluations: ev.evals,
        status,
        fixed,
        at_bound,
        noise_variance: scale,
    })
}

/// Correlation matrix from a covariance over the `estimated` parameters.
pub(crate) fn correlation(
    covariance: &[f64],
    std_errors: &[f64],
    estimated: &[usize],
    np: usize,
) -> Vec<f64> {
    let mut out = vec![0.0; np * np];
    for &a in estimated {
        for &b in estimated {
            let d = std_errors[a] * std_errors[b];
            out[a * np + b] = if a == b {
                1.0
            } else if d > 0.0 {
                covariance[a * np + b] / d
            } else {
                0.0
            };
        }
    }
    out
}

fn clip(v: f64, spec: &ParamSpec) -> f64 {
    let v = spec.lower.map_or(v, |l| v.max(l));
    spec.upper.map_or(v, |u| v.min(u))
}

/// Solves `M x = b` in place for the symmetric positive definite `k × k` matrix whose lower
/// triangle is in `m` (row-major), by Cholesky. Returns false if `M` is not positive definite.
pub(crate) fn solve_spd(m: &mut [f64], b: &mut [f64], k: usize) -> bool {
    for j in 0..k {
        let mut dj = m[j * k + j];
        for q in 0..j {
            dj -= m[j * k + q] * m[j * k + q];
        }
        if dj.is_nan() || dj <= 0.0 || !dj.is_finite() {
            return false;
        }
        let lj = dj.sqrt();
        m[j * k + j] = lj;
        for r in j + 1..k {
            let mut v = m[r * k + j];
            for q in 0..j {
                v -= m[r * k + q] * m[j * k + q];
            }
            m[r * k + j] = v / lj;
        }
    }
    for r in 0..k {
        let mut v = b[r];
        for q in 0..r {
            v -= m[r * k + q] * b[q];
        }
        b[r] = v / m[r * k + r];
    }
    for r in (0..k).rev() {
        let mut v = b[r];
        for q in r + 1..k {
            v -= m[q * k + r] * b[q];
        }
        b[r] = v / m[r * k + r];
    }
    true
}

/// Model evaluation with finite-difference fallbacks and an evaluation counter.
struct Evaluator<'a> {
    model: &'a dyn OdrModel,
    np: usize,
    /// Typical |x|, for the step of the x derivative near x = 0.
    x_scale: f64,
    evals: usize,
}

impl Evaluator<'_> {
    fn eval(&mut self, x: &[f64], p: &[f64], out: &mut [f64]) {
        self.model.eval(x, p, out);
        self.evals += 1;
    }

    fn jacobian(&mut self, x: &[f64], p: &[f64], jac: &mut [f64]) {
        if self.model.jacobian(x, p, jac) {
            return;
        }
        let n = x.len();
        let (mut fp, mut fm) = (vec![0.0; n], vec![0.0; n]);
        let mut q = p.to_vec();
        for j in 0..self.np {
            let h = f64::EPSILON.cbrt() * p[j].abs().max(f64::EPSILON.sqrt());
            q[j] = p[j] + h;
            let hp = q[j] - p[j];
            self.eval(x, &q, &mut fp);
            q[j] = p[j] - h;
            let hm = p[j] - q[j];
            self.eval(x, &q, &mut fm);
            q[j] = p[j];
            for i in 0..n {
                jac[i * self.np + j] = (fp[i] - fm[i]) / (hp + hm);
            }
        }
    }

    fn x_derivative(&mut self, x: &[f64], p: &[f64], out: &mut [f64]) {
        if self.model.x_derivative(x, p, out) {
            return;
        }
        // The model is pointwise, so all points are perturbed at once.
        let n = x.len();
        let h: Vec<f64> = x
            .iter()
            .map(|v| f64::EPSILON.cbrt() * v.abs().max(self.x_scale))
            .collect();
        let xp: Vec<f64> = (0..n).map(|i| x[i] + h[i]).collect();
        let xm: Vec<f64> = (0..n).map(|i| x[i] - h[i]).collect();
        let (mut fp, mut fm) = (vec![0.0; n], vec![0.0; n]);
        self.eval(&xp, p, &mut fp);
        self.eval(&xm, p, &mut fm);
        for i in 0..n {
            out[i] = (fp[i] - fm[i]) / (xp[i] - xm[i]);
        }
    }
}
