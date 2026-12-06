//! Nonlinear least-squares curve fitting (FIT-03).
//!
//! [`fit`] minimises `χ² = Σ wᵢ (yᵢ − f(xᵢ; p))²` with Levenberg–Marquardt and a trust-region
//! step, ported from MINPACK `lmder` (module `minpack`), and returns everything a fit report
//! needs ([`FitResult`]). [`bands`] computes confidence and prediction bands.
//!
//! # Conventions
//!
//! - **Skipped points:** points whose `y` or weight is NaN, and points with weight 0
//!   (`Weights::Direct`) or infinite σ (`Weights::Sigma`), do not take part in the fit and
//!   are not counted in the degrees of freedom. Their entry in [`FitResult::residuals`] is
//!   still `y − f` (NaN if `y` is NaN).
//! - **Fixed parameters** are excluded from the optimisation; their standard error,
//!   covariance and correlation entries are 0.
//! - **Bounds** use a smooth transformation (MINUIT/lmfit style, see `transform`), so every
//!   trial point is feasible. A start value outside the bounds is moved inside. A parameter
//!   that ends on a bound (relative tolerance [`FitOptions::bound_tolerance`]) is set exactly
//!   to the bound, reported in [`FitResult::at_bound`] and treated like a fixed parameter for
//!   the covariance and the degrees of freedom.
//! - **Standard errors:** the covariance `(JᵀWJ)⁻¹` is scaled by the reduced
//!   χ² when no weights or direct weights are given. With `Weights::Sigma` the σ are taken as
//!   absolute measurement errors and the covariance is not scaled. [`ErrorScaling`] overrides
//!   both.
//! - **Rank deficiency:** the covariance is computed with an SVD of the column-scaled
//!   Jacobian (faer). Singular values below a relative threshold are dropped
//!   (pseudo-inverse), [`FitResult::rank`] is reduced and [`FitResult::dependent`] marks the
//!   parameters involved. The result never contains NaN because of a singular Jacobian.

pub mod compare;
pub(crate) mod covariance;
pub mod diagnostics;
pub mod evaluate;
pub mod global;
pub mod implicit;
mod minpack;
pub mod nonparametric;
pub mod odr;
mod robust;
pub mod surface;
mod transform;
pub mod user;

pub use self::user::{CompiledFunction, UserFunction, UserFunctionError, UserModel, UserParam};

pub use self::compare::{
    CompareError, Criterion, DatasetComparison, FTest, InfoComparison, ModelScore,
    compare_datasets, compare_datasets_with_progress, compare_models, f_test,
};
pub use self::global::{
    DatasetFit, GlobalDataset, GlobalFitResult, GlobalProblem, ReplicaFit, ReplicaModel,
    global_fit, global_fit_with_progress, replica_fit,
};
pub use self::implicit::{
    Circle, Ellipse, ImplicitFn, ImplicitModel, ImplicitResult, circle_guess, implicit_fit,
};
pub use self::odr::{FnModel, OdrData, OdrModel, OdrOptions, OdrResult, odr, odr_with_progress};
pub use self::robust::RobustMode;
pub use self::surface::{
    SurfaceFit, SurfaceGrid, SurfaceModel, SurfacePoints, fit_surface, fit_surface_with_progress,
    grid_points, surface_grid,
};

use std::fmt;

use statrs::distribution::{ContinuousCDF, StudentsT};

use self::transform::Bound;

/// A model y = f(x; p). x is opaque to the engine (the caller captures it).
pub trait Model {
    /// Number of parameters p.
    fn n_params(&self) -> usize;
    /// Number of data points (model values).
    fn n_points(&self) -> usize;
    /// Model values for parameters p, written to out (len n_points).
    fn eval(&self, p: &[f64], out: &mut [f64]);
    /// Jacobian d f_i / d p_j, row-major (n_points × n_params). Return false if not
    /// available; the engine then uses finite differences (forward, adaptive step).
    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let _ = (p, jac);
        false
    }
}

/// How the parameter covariance is scaled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorScaling {
    /// Scale by the reduced χ² unless the weights are `Weights::Sigma`.
    #[default]
    Auto,
    /// Always scale by the reduced χ².
    Always,
    /// Never scale: covariance = (JᵀWJ)⁻¹.
    Never,
}

/// Options controlling [`fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct FitOptions {
    /// Residual reweighting applied around the least-squares solver.
    pub robust: RobustMode,
    /// Maximum number of iterations (Jacobian evaluations).
    pub max_iterations: usize,
    /// Maximum number of model evaluations, including those for finite differences.
    pub max_evaluations: usize,
    /// Stop when both the actual and predicted relative reductions of χ² are at most ftol.
    pub ftol: f64,
    /// Stop when the relative change of the (scaled) parameters is at most xtol.
    pub xtol: f64,
    /// Stop when the cosine between the residuals and every Jacobian column is at most gtol.
    pub gtol: f64,
    /// Initial trust-region radius relative to the scaled parameter norm (MINPACK `factor`).
    pub step_bound: f64,
    /// Scale parameters by the Jacobian column norms (MINPACK `mode = 1`). Recommended.
    pub scale_parameters: bool,
    /// Relative step of the forward-difference Jacobian; the step for parameter j is
    /// `fd_step · |p_j|` (or `fd_step` if `p_j = 0`), directed away from a nearby bound.
    pub fd_step: f64,
    /// Relative tolerance for reporting a parameter as stuck on a bound.
    pub bound_tolerance: f64,
    /// Singular values of the column-normalised Jacobian below `rank_tolerance · σ_max` count
    /// as rank loss for the covariance. The default 1e-9 lies well below the conditioning
    /// of all NIST StRD problems (smallest ratio ≈ 2e-5, Bennett5) and well above the noise
    /// of a central-difference Jacobian.
    pub rank_tolerance: f64,
    /// Covariance scaling convention.
    pub error_scaling: ErrorScaling,
}

impl Default for FitOptions {
    fn default() -> Self {
        Self {
            robust: RobustMode::Off,
            max_iterations: 1000,
            max_evaluations: 20_000,
            ftol: 1e-15,
            xtol: 1e-15,
            gtol: 1e-15,
            step_bound: 100.0,
            scale_parameters: true,
            fd_step: f64::EPSILON.sqrt(),
            bound_tolerance: 1e-6,
            rank_tolerance: 1e-9,
            error_scaling: ErrorScaling::Auto,
        }
    }
}

/// Weighting of the data points.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Weights {
    /// All weights 1.
    #[default]
    None,
    /// Measurement errors σᵢ give weights 1/σᵢ².
    Sigma(Vec<f64>),
    /// Weights wᵢ used as given.
    Direct(Vec<f64>),
}

/// Start value and constraints of one parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    /// Start value (or the value of a fixed parameter).
    pub initial: f64,
    /// Keep the parameter at `initial`.
    pub fixed: bool,
    /// Lower bound.
    pub lower: Option<f64>,
    /// Upper bound.
    pub upper: Option<f64>,
}

impl ParamSpec {
    /// A free, unbounded parameter.
    pub fn free(initial: f64) -> Self {
        Self {
            initial,
            fixed: false,
            lower: None,
            upper: None,
        }
    }

    /// A fixed parameter.
    pub fn fixed(value: f64) -> Self {
        Self {
            fixed: true,
            ..Self::free(value)
        }
    }

    /// A free parameter with bounds (either may be `None`).
    pub fn bounded(initial: f64, lower: Option<f64>, upper: Option<f64>) -> Self {
        Self {
            lower,
            upper,
            ..Self::free(initial)
        }
    }
}

/// Why the optimiser stopped (MINPACK `info` codes 1–8, plus engine-specific states).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Relative reduction of χ² at most ftol (MINPACK 1).
    Ftol,
    /// Relative parameter change at most xtol (MINPACK 2).
    Xtol,
    /// Both ftol and xtol (MINPACK 3).
    FtolAndXtol,
    /// Residuals orthogonal to the Jacobian columns within gtol (MINPACK 4); also an exact fit.
    Gtol,
    /// Iteration limit reached.
    MaxIterations,
    /// Evaluation limit reached (MINPACK 5).
    MaxEvaluations,
    /// ftol too small, no further reduction of χ² possible (MINPACK 6).
    FtolTooSmall,
    /// xtol too small, no further improvement of the parameters possible (MINPACK 7).
    XtolTooSmall,
    /// gtol too small, residuals orthogonal to the Jacobian to machine precision (MINPACK 8).
    GtolTooSmall,
    /// The model produced non-finite residuals at the start values.
    NonFiniteResiduals,
    /// The Jacobian contained non-finite values; the last finite parameters are returned.
    NonFiniteJacobian,
    /// All parameters are fixed; only the statistics were computed.
    NoFreeParameters,
}

impl Status {
    /// True if the optimiser stopped at a (local) minimum. The "too small" states mean the
    /// tolerance cannot be reached in floating point, which is a minimum for practical
    /// purposes.
    pub fn is_converged(self) -> bool {
        matches!(
            self,
            Status::Ftol
                | Status::Xtol
                | Status::FtolAndXtol
                | Status::Gtol
                | Status::FtolTooSmall
                | Status::XtolTooSmall
                | Status::GtolTooSmall
                | Status::NoFreeParameters
        )
    }

    /// A short human-readable description.
    pub fn description(self) -> &'static str {
        match self {
            Status::Ftol => "converged: relative chi-square reduction below ftol",
            Status::Xtol => "converged: relative parameter change below xtol",
            Status::FtolAndXtol => {
                "converged: chi-square reduction and parameter change below tolerance"
            }
            Status::Gtol => "converged: gradient below gtol",
            Status::MaxIterations => "stopped: maximum number of iterations reached",
            Status::MaxEvaluations => "stopped: maximum number of function evaluations reached",
            Status::FtolTooSmall => {
                "converged: no further chi-square reduction possible (ftol too small)"
            }
            Status::XtolTooSmall => {
                "converged: no further parameter improvement possible (xtol too small)"
            }
            Status::GtolTooSmall => {
                "converged: gradient zero to machine precision (gtol too small)"
            }
            Status::NonFiniteResiduals => "failed: model is not finite at the start values",
            Status::NonFiniteJacobian => "stopped: Jacobian is not finite",
            Status::NoFreeParameters => "no free parameters",
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

/// Errors that prevent a fit from running.
#[derive(Clone, Debug, PartialEq)]
pub enum FitError {
    /// The caller cancelled the computation.
    Cancelled,
    /// An input has the wrong length.
    DimensionMismatch {
        /// Which input.
        what: &'static str,
        /// Expected length.
        expected: usize,
        /// Actual length.
        actual: usize,
    },
    /// A weight is negative or a σ is zero/negative.
    InvalidWeight {
        /// Point index.
        index: usize,
    },
    /// Lower bound above upper bound, or a bound is NaN.
    InvalidBounds {
        /// Parameter index.
        param: usize,
    },
    /// Fewer usable points than free parameters.
    NotEnoughData {
        /// Usable points.
        points: usize,
        /// Free parameters.
        params: usize,
    },
    /// The model is not finite at the start values.
    NonFiniteStart,
    /// A linear-algebra routine failed.
    Numerical(String),
}

impl fmt::Display for FitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Cancelled."),
            FitError::DimensionMismatch {
                what,
                expected,
                actual,
            } => write!(f, "{what} has length {actual}, expected {expected}"),
            FitError::InvalidWeight { index } => write!(f, "invalid weight at point {index}"),
            FitError::InvalidBounds { param } => write!(f, "invalid bounds for parameter {param}"),
            FitError::NotEnoughData { points, params } => write!(
                f,
                "{points} usable data points are not enough for {params} free parameters"
            ),
            FitError::NonFiniteStart => f.write_str("the model is not finite at the start values"),
            FitError::Numerical(msg) => write!(f, "numerical failure: {msg}"),
        }
    }
}

impl std::error::Error for FitError {}

/// Everything a fit report needs. Matrices are `p × p` row-major over all parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct FitResult {
    /// Fitted parameters (fixed ones unchanged).
    pub params: Vec<f64>,
    /// Standard errors (0 for fixed and at-bound parameters).
    pub std_errors: Vec<f64>,
    /// Covariance matrix, scaled according to [`FitOptions::error_scaling`].
    pub covariance: Vec<f64>,
    /// Correlation matrix (diagonal 1 for estimated parameters, 0 otherwise).
    pub correlation: Vec<f64>,
    /// Weighted sum of squared residuals Σ wᵢ rᵢ².
    pub chi2: f64,
    /// χ² / dof (NaN if dof = 0).
    pub reduced_chi2: f64,
    /// Degrees of freedom: used points − estimated parameters.
    pub dof: usize,
    /// Weighted coefficient of determination 1 − χ²/TSS_w.
    pub r_squared: f64,
    /// Adjusted R²: 1 − (1 − R²)(n − 1)/dof.
    pub adj_r_squared: f64,
    /// Unweighted residual sum of squares Σ rᵢ² over the used points.
    pub rss: f64,
    /// Akaike information criterion n·ln(χ²/n) + 2K with K = estimated parameters + 1.
    pub aic: f64,
    /// Small-sample corrected AIC: AIC + 2K(K+1)/(n−K−1) (NaN if n ≤ K + 1).
    pub aicc: f64,
    /// Bayesian information criterion n·ln(χ²/n) + K·ln n.
    pub bic: f64,
    /// Unweighted residuals yᵢ − f(xᵢ) for all points (also skipped ones).
    pub residuals: Vec<f64>,
    /// Weighted hat-matrix diagonal in input order (NaN for skipped observations).
    pub leverage: Vec<f64>,
    /// Internally studentised residuals in input order (NaN when undefined).
    pub studentised: Vec<f64>,
    /// Iterations (Jacobian evaluations).
    pub iterations: usize,
    /// Model evaluations, including finite-difference evaluations.
    pub evaluations: usize,
    /// Why the optimiser stopped.
    pub status: Status,
    /// Parameters fixed by the caller.
    pub fixed: Vec<bool>,
    /// Parameters that ended on a bound (set exactly to it).
    pub at_bound: Vec<bool>,
    /// Number of points used in the fit.
    pub n_used: usize,
    /// Numerical rank of the Jacobian of the estimated parameters at the solution.
    pub rank: usize,
    /// Parameters involved in a rank deficiency (not separately determined by the data).
    pub dependent: Vec<bool>,
    /// Variance of an observation with unit weight used for prediction bands (the reduced
    /// χ² if errors are scaled, else 1).
    pub noise_variance: f64,
    /// Robust weights in input order, normalised to [0, 1]; empty for ordinary fits.
    pub robust_weights: Vec<f64>,
    /// Number of reweighted fits, excluding the initial least-squares fit.
    pub robust_iterations: usize,
    /// Whether reweighting reached the parameter tolerance before the iteration limit.
    pub robust_converged: bool,
}

impl FitResult {
    /// Number of estimated parameters (free and not on a bound).
    pub fn n_estimated(&self) -> usize {
        self.fixed
            .iter()
            .zip(&self.at_bound)
            .filter(|&(&f, &b)| !f && !b)
            .count()
    }
}

/// Fits `model` to `y`. See the module documentation for the conventions.
pub fn fit(
    model: &dyn Model,
    y: &[f64],
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
) -> Result<FitResult, FitError> {
    fit_with_progress(model, y, weights, params, opts, None)
}

/// Runs [`fit`] with progress and cancellation at each optimiser iteration.
pub fn fit_with_progress(
    model: &dyn Model,
    y: &[f64],
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<FitResult, FitError> {
    if opts.robust != RobustMode::Off {
        return robust::fit(model, y, weights, params, opts, progress);
    }
    least_squares(model, y, weights, params, opts, progress)
}

fn least_squares(
    model: &dyn Model,
    y: &[f64],
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<FitResult, FitError> {
    crate::checkpoint(progress, 0.0, FitError::Cancelled)?;
    let n_points = model.n_points();
    let n_params = model.n_params();
    check_len("y", n_points, y.len())?;
    check_len("params", n_params, params.len())?;

    // Weights, point selection.
    let w = point_weights(weights, n_points)?;
    let used: Vec<usize> = (0..n_points)
        .filter(|&i| y[i].is_finite() && w[i] > 0.0 && w[i].is_finite())
        .collect();
    let sw: Vec<f64> = used.iter().map(|&i| w[i].sqrt()).collect();

    // Parameters.
    let mut p_full = Vec::with_capacity(n_params);
    let mut free = Vec::new();
    let mut bounds = Vec::new();
    let mut at_bound = vec![false; n_params];
    for (j, spec) in params.iter().enumerate() {
        let bad = |b: Option<f64>| b.is_some_and(f64::is_nan);
        if bad(spec.lower)
            || bad(spec.upper)
            || matches!((spec.lower, spec.upper), (Some(l), Some(u)) if l > u)
        {
            return Err(FitError::InvalidBounds { param: j });
        }
        if spec.fixed {
            p_full.push(spec.initial);
        } else if let Some(lower) = spec.lower.filter(|&l| Some(l) == spec.upper) {
            p_full.push(lower);
            at_bound[j] = true;
        } else {
            let b = Bound::new(spec.lower, spec.upper);
            p_full.push(b.feasible_start(spec.initial));
            free.push(j);
            bounds.push(b);
        }
    }
    if used.len() < free.len() {
        return Err(FitError::NotEnoughData {
            points: used.len(),
            params: free.len(),
        });
    }

    let mut problem = Inner {
        model,
        y,
        used: &used,
        sw: &sw,
        free: &free,
        bounds: &bounds,
        p: p_full,
        f: vec![0.0; n_points],
        jac: vec![0.0; n_points * n_params],
        analytic: true,
        fd_step: opts.fd_step,
        extra_evals: 0,
    };

    let (status, iterations, evaluations) = if free.is_empty() || used.is_empty() {
        (Status::NoFreeParameters, 0, 0)
    } else {
        let u0: Vec<f64> = free
            .iter()
            .zip(&bounds)
            .map(|(&j, b)| b.to_internal(problem.p[j]))
            .collect();
        let ctl = minpack::Control {
            ftol: opts.ftol,
            xtol: opts.xtol,
            gtol: opts.gtol,
            max_iterations: opts.max_iterations,
            max_evaluations: opts.max_evaluations,
            factor: opts.step_bound,
            scale_diag: opts.scale_parameters,
        };
        let out = minpack::lmder(&mut problem, &u0, &ctl, progress)?;
        if out.status == Status::NonFiniteResiduals {
            return Err(FitError::NonFiniteStart);
        }
        problem.set_internal(&out.x);
        (
            out.status,
            out.iterations,
            out.evaluations + problem.extra_evals,
        )
    };

    // Snap parameters that ended on a bound.
    let mut p = problem.p.clone();
    for (&j, b) in free.iter().zip(&bounds) {
        if let Some(v) = b.active(p[j], opts.bound_tolerance) {
            p[j] = v;
            at_bound[j] = true;
        }
    }
    let fixed: Vec<bool> = params.iter().map(|s| s.fixed).collect();
    let estimated: Vec<usize> = (0..n_params)
        .filter(|&j| !fixed[j] && !at_bound[j])
        .collect();

    // Final model values and residual statistics.
    let mut f = vec![0.0; n_points];
    model.eval(&p, &mut f);
    let residuals: Vec<f64> = y.iter().zip(&f).map(|(y, f)| y - f).collect();
    if used.iter().any(|&i| !residuals[i].is_finite()) {
        return Err(FitError::NonFiniteStart);
    }
    let n = used.len();
    let chi2: f64 = used.iter().map(|&i| w[i] * residuals[i].powi(2)).sum();
    let rss: f64 = used.iter().map(|&i| residuals[i].powi(2)).sum();
    let dof = n - estimated.len();
    let reduced_chi2 = if dof > 0 { chi2 / dof as f64 } else { f64::NAN };
    let sum_w: f64 = used.iter().map(|&i| w[i]).sum();
    let y_mean = used.iter().map(|&i| w[i] * y[i]).sum::<f64>() / sum_w;
    let tss: f64 = used.iter().map(|&i| w[i] * (y[i] - y_mean).powi(2)).sum();
    let r_squared = 1.0 - chi2 / tss;
    let adj_r_squared = 1.0 - (1.0 - r_squared) * (n as f64 - 1.0) / dof as f64;
    let nf = n as f64;
    let k = (estimated.len() + 1) as f64;
    let log_term = nf * (chi2 / nf).ln();
    let aic = log_term + 2.0 * k;
    let aicc = if nf - k - 1.0 > 0.0 {
        aic + 2.0 * k * (k + 1.0) / (nf - k - 1.0)
    } else {
        f64::NAN
    };
    let bic = log_term + k * nf.ln();

    // Covariance from the weighted Jacobian of the estimated parameters.
    let scale = match (opts.error_scaling, weights) {
        (ErrorScaling::Never, _) | (ErrorScaling::Auto, Weights::Sigma(_)) => 1.0,
        _ => reduced_chi2,
    };
    let mut jw = vec![0.0; n * estimated.len()];
    let mut evaluations = evaluations;
    if !estimated.is_empty() {
        let mut mask = vec![false; n_params];
        for &j in &estimated {
            mask[j] = true;
        }
        let mut jac = vec![0.0; n_points * n_params];
        evaluations += model_jacobian_masked(model, &p, &mask, params, &mut jac);
        // Column-major n × k.
        for (c, &j) in estimated.iter().enumerate() {
            for (r, &i) in used.iter().enumerate() {
                jw[r + c * n] = sw[r] * jac[i * n_params + j];
            }
        }
    }
    let cov = covariance::covariance_with_leverage(&jw, n, estimated.len(), opts.rank_tolerance)?;
    let mut leverage = vec![f64::NAN; n_points];
    let mut studentised = leverage.clone();
    for (row, &i) in used.iter().enumerate() {
        let h = cov.leverage[row].clamp(0.0, 1.0);
        leverage[i] = h;
        let variance = reduced_chi2 * (1.0 - h);
        if variance > 0.0 {
            studentised[i] = residuals[i] * sw[row] / variance.sqrt();
        }
    }

    let mut covariance = vec![0.0; n_params * n_params];
    let mut correlation = vec![0.0; n_params * n_params];
    let mut std_errors = vec![0.0; n_params];
    let mut dependent = vec![false; n_params];
    let ke = estimated.len();
    for (a, &ja) in estimated.iter().enumerate() {
        dependent[ja] = cov.dependent[a];
        for (b, &jb) in estimated.iter().enumerate() {
            covariance[ja * n_params + jb] = scale * cov.matrix[a * ke + b];
        }
    }
    for &j in &estimated {
        std_errors[j] = covariance[j * n_params + j].max(0.0).sqrt();
    }
    for &ja in &estimated {
        for &jb in &estimated {
            let d = std_errors[ja] * std_errors[jb];
            correlation[ja * n_params + jb] = if ja == jb {
                1.0
            } else if d > 0.0 {
                covariance[ja * n_params + jb] / d
            } else {
                0.0
            };
        }
    }

    crate::checkpoint(progress, 1.0, FitError::Cancelled)?;
    Ok(FitResult {
        params: p,
        std_errors,
        covariance,
        correlation,
        chi2,
        reduced_chi2,
        dof,
        r_squared,
        adj_r_squared,
        rss,
        aic,
        aicc,
        bic,
        residuals,
        leverage,
        studentised,
        iterations,
        evaluations,
        status,
        fixed,
        at_bound,
        n_used: n,
        rank: cov.rank,
        dependent,
        noise_variance: scale,
        robust_weights: Vec::new(),
        robust_iterations: 0,
        robust_converged: true,
    })
}

/// Confidence and prediction band half-widths at the fitted points (or at new points via a
/// second model instance), level e.g. 0.95.
///
/// The confidence half-width is `t · √(gᵀ C g)` with `g = ∂f/∂p` at the fitted parameters,
/// `C` the covariance of `result` and `t` the two-sided Student-t quantile with `result.dof`
/// degrees of freedom. The prediction half-width adds the variance of one new observation of
/// unit weight, [`FitResult::noise_variance`]: `t · √(s² + gᵀ C g)`. With dof = 0 both are NaN.
pub fn bands(model: &dyn Model, result: &FitResult, level: f64) -> (Vec<f64>, Vec<f64>) {
    bands_with_coverage(model, result, level, false)
}

/// Band half-widths with pointwise t or simultaneous Scheffé-type coverage.
pub fn bands_with_coverage(
    model: &dyn Model,
    result: &FitResult,
    level: f64,
    simultaneous: bool,
) -> (Vec<f64>, Vec<f64>) {
    band_widths(
        model,
        BandFit {
            params: &result.params,
            covariance: &result.covariance,
            dof: result.dof,
            estimated: result.n_estimated(),
            noise_variance: result.noise_variance,
        },
        level,
        simultaneous,
    )
}

/// Fit statistics needed to evaluate a band at new X values.
pub struct BandFit<'a> {
    /// Fitted coefficients.
    pub params: &'a [f64],
    /// Row-major coefficient covariance.
    pub covariance: &'a [f64],
    /// Residual degrees of freedom.
    pub dof: usize,
    /// Number of estimated coefficients.
    pub estimated: usize,
    /// Variance of an observation of unit weight.
    pub noise_variance: f64,
}

/// Confidence and prediction half-widths using the stored fit statistics.
pub fn band_widths(
    model: &dyn Model,
    result: BandFit<'_>,
    level: f64,
    simultaneous: bool,
) -> (Vec<f64>, Vec<f64>) {
    let m = model.n_points();
    let np = model.n_params();
    if result.dof == 0
        || np != result.params.len()
        || result.covariance.len() != np * np
        || !(0.0..1.0).contains(&level)
    {
        return (vec![f64::NAN; m], vec![f64::NAN; m]);
    }
    let dof = result.dof as f64;
    let p = result.estimated as f64;
    let t = if simultaneous && p > 1.0 {
        // Invert the survival function, including its large-sample implementation.
        let tail = 1.0 - level;
        let (mut lo, mut hi) = (0.0, 1.0);
        while f_sf(hi, p, dof) > tail {
            hi *= 2.0;
        }
        for _ in 0..64 {
            let mid = lo + (hi - lo) / 2.0;
            if f_sf(mid, p, dof) > tail {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (p * hi).sqrt()
    } else {
        -student_t_quantile((1.0 - level) / 2.0, dof)
    };
    let mask: Vec<bool> = (0..np)
        .map(|j| result.covariance[j * np + j] > 0.0)
        .collect();
    let mut jac = vec![0.0; m * np];
    let specs: Vec<ParamSpec> = result.params.iter().map(|&v| ParamSpec::free(v)).collect();
    model_jacobian_masked(model, result.params, &mask, &specs, &mut jac);
    let mut conf = Vec::with_capacity(m);
    let mut pred = Vec::with_capacity(m);
    for i in 0..m {
        let g = &jac[i * np..(i + 1) * np];
        let mut var = 0.0;
        for a in (0..np).filter(|&a| mask[a]) {
            for b in (0..np).filter(|&b| mask[b]) {
                var += g[a] * result.covariance[a * np + b] * g[b];
            }
        }
        let var = var.max(0.0);
        conf.push(t * var.sqrt());
        pred.push(t * (var + result.noise_variance).sqrt());
    }
    (conf, pred)
}

/// Quantile of Student's t distribution with `dof` degrees of freedom.
///
/// From 1000 degrees of freedom on, the Cornish–Fisher expansion around the normal quantile
/// (Abramowitz & Stegun 26.7.5, four terms, error far below 10⁻⁹): statrs' inversion drifts
/// there (t₀.₉₇₅ = 1.8266 instead of 1.95996 for 10⁷), which made confidence limits of fits
/// and statistics of large data sets too narrow.
pub fn student_t_quantile(p: f64, dof: f64) -> f64 {
    if dof >= 1000.0 {
        let z = match statrs::distribution::Normal::new(0.0, 1.0) {
            Ok(n) => n.inverse_cdf(p),
            Err(_) => return f64::NAN,
        };
        let z2 = z * z;
        let g1 = (z2 + 1.0) * z / 4.0;
        let g2 = ((5.0 * z2 + 16.0) * z2 + 3.0) * z / 96.0;
        let g3 = (((3.0 * z2 + 19.0) * z2 + 17.0) * z2 - 15.0) * z / 384.0;
        let g4 = ((((79.0 * z2 + 776.0) * z2 + 1482.0) * z2 - 1920.0) * z2 - 945.0) * z / 92160.0;
        let v = 1.0 / dof;
        return z + v * (g1 + v * (g2 + v * (g3 + v * g4)));
    }
    match StudentsT::new(0.0, 1.0, dof) {
        Ok(d) => d.inverse_cdf(p),
        Err(_) => f64::NAN,
    }
}

/// Upper tail `P(T > t)` of Student's t distribution with `dof` degrees of freedom.
///
/// From 10⁵ degrees of freedom on, `t` is mapped to the normal deviate `z` with
/// `student_t_quantile(Φ(z)) = t` (Newton on the Cornish–Fisher polynomial) and `Φ(−z)` is
/// returned: statrs' incomplete beta stops its continued fraction too early there (relative
/// error 1.6·10⁻⁸ at 10⁷ degrees of freedom).
pub fn student_t_sf(t: f64, dof: f64) -> f64 {
    if t.is_nan() || dof.is_nan() || dof <= 0.0 {
        return f64::NAN;
    }
    if dof < 1e5 {
        return match StudentsT::new(0.0, 1.0, dof) {
            Ok(d) => d.sf(t),
            Err(_) => f64::NAN,
        };
    }
    // Beyond |t| = 40 the tail underflows (it is below 10⁻³⁴⁸ for dof ≥ 10⁵).
    if t.abs() > 40.0 {
        return if t > 0.0 { 0.0 } else { 1.0 };
    }
    let v = 1.0 / dof;
    let mut z = t;
    for _ in 0..20 {
        let z2 = z * z;
        let g1 = (z2 + 1.0) * z / 4.0;
        let g2 = ((5.0 * z2 + 16.0) * z2 + 3.0) * z / 96.0;
        let g3 = (((3.0 * z2 + 19.0) * z2 + 17.0) * z2 - 15.0) * z / 384.0;
        let g4 = ((((79.0 * z2 + 776.0) * z2 + 1482.0) * z2 - 1920.0) * z2 - 945.0) * z / 92160.0;
        let d1 = (3.0 * z2 + 1.0) / 4.0;
        let d2 = ((25.0 * z2 + 48.0) * z2 + 3.0) / 96.0;
        let d3 = (((21.0 * z2 + 95.0) * z2 + 51.0) * z2 - 15.0) / 384.0;
        let d4 = ((((711.0 * z2 + 5432.0) * z2 + 7410.0) * z2 - 5760.0) * z2 - 945.0) / 92160.0;
        let h = z + v * (g1 + v * (g2 + v * (g3 + v * g4))) - t;
        let dh = 1.0 + v * (d1 + v * (d2 + v * (d3 + v * d4)));
        let step = h / dh;
        z -= step;
        if step.abs() <= 1e-16 * z.abs().max(1e-300) {
            break;
        }
    }
    0.5 * statrs::function::erf::erfc(z / std::f64::consts::SQRT_2)
}

/// Upper tail `P(X > x)` of the F distribution with `dfn` and `dfd` degrees of freedom.
///
/// `dfn = 1` uses [`student_t_sf`] (`F(1, ν) = t²(ν)`). From `dfd = 10⁵` on, for a whole
/// `dfn ≤ 10⁴`, it sums the exact finite series `I_w(a, b+1) = I_w(a, b) + T_b` with
/// `w = dfd/(dfd + dfn·x)`, `a = dfd/2`, `T_b = wᵃ(1−w)ᵇ Γ(a+b)/(Γ(a) Γ(b+1))`, starting
/// from `I_w(a, 0) = 0` (even `dfn`) or `I_w(a, ½) = 2·P(T > √(dfn·x))` (odd `dfn`); statrs'
/// incomplete beta has a relative error near 10⁻⁸ there. Otherwise statrs.
pub fn f_sf(x: f64, dfn: f64, dfd: f64) -> f64 {
    if x.is_nan() || !(dfn > 0.0 && dfd > 0.0) {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    if x.is_infinite() {
        return 0.0;
    }
    if dfn == 1.0 {
        return (2.0 * student_t_sf(x.sqrt(), dfd)).min(1.0);
    }
    if dfd < 1e5 || dfn.fract() != 0.0 || dfn > 1e4 {
        return match statrs::distribution::FisherSnedecor::new(dfn, dfd) {
            Ok(d) => d.sf(x),
            Err(_) => f64::NAN,
        };
    }
    let a = 0.5 * dfd;
    let mx = dfn * x;
    // ln w and ln(1 − w) without cancellation.
    let ln_w = -(mx / dfd).ln_1p();
    let ln_1mw = (mx / (dfd + mx)).ln();
    let (mut b, mut sum, mut ln_t) = if dfn % 2.0 == 0.0 {
        (0.0, 0.0, a * ln_w)
    } else {
        // Γ(a+½)/Γ(a) = √a (1 − 1/(8a) + 1/(128a²) + 5/(1024a³) − 21/(32768a⁴) …), a ≥ 5·10⁴.
        let r = 1.0 / a;
        let ratio = 0.5 * a.ln()
            + (-r / 8.0 + r * r / 128.0 + 5.0 * r.powi(3) / 1024.0 - 21.0 * r.powi(4) / 32768.0)
                .ln_1p();
        // Γ(3/2) = √π/2.
        let ln_gamma_3_2 = (0.5 * std::f64::consts::PI.sqrt()).ln();
        (
            0.5,
            2.0 * student_t_sf(mx.sqrt(), dfd),
            a * ln_w + 0.5 * ln_1mw + ratio - ln_gamma_3_2,
        )
    };
    while b < 0.5 * dfn - 0.25 {
        sum += ln_t.exp();
        ln_t += ln_1mw + ((a + b) / (b + 1.0)).ln();
        b += 1.0;
    }
    sum.min(1.0)
}

/// Jacobian of `model` at `p` (row-major n_points × n_params): analytic if the model
/// provides one, else central differences. Returns the number of model evaluations used.
pub fn model_jacobian(model: &dyn Model, p: &[f64], jac: &mut [f64]) -> usize {
    let specs: Vec<ParamSpec> = p.iter().map(|&v| ParamSpec::free(v)).collect();
    model_jacobian_masked(model, p, &vec![true; p.len()], &specs, jac)
}

/// Like [`model_jacobian`], with finite differences only for the columns in `mask` (other
/// columns are left untouched). Central differences (step `ε^⅓ · |p|`) are used for the
/// accuracy the covariance and the rank decision need; near a bound of `specs` a one-sided
/// difference pointing into the feasible region is used instead.
fn model_jacobian_masked(
    model: &dyn Model,
    p: &[f64],
    mask: &[bool],
    specs: &[ParamSpec],
    jac: &mut [f64],
) -> usize {
    if model.jacobian(p, jac) {
        return 0;
    }
    let m = model.n_points();
    let np = model.n_params();
    let mut q = p.to_vec();
    let mut fp = vec![0.0; m];
    let mut fm = vec![0.0; m];
    let mut f0: Option<Vec<f64>> = None;
    let mut evals = 0;
    for j in (0..np).filter(|&j| mask[j]) {
        let h = f64::EPSILON.cbrt() * p[j].abs().max(f64::EPSILON.sqrt());
        let lo_ok = specs[j].lower.is_none_or(|l| p[j] - h >= l);
        let hi_ok = specs[j].upper.is_none_or(|u| p[j] + h <= u);
        if lo_ok && hi_ok {
            q[j] = p[j] + h;
            let hp = q[j] - p[j];
            model.eval(&q, &mut fp);
            q[j] = p[j] - h;
            let hm = p[j] - q[j];
            model.eval(&q, &mut fm);
            evals += 2;
            for i in 0..m {
                jac[i * np + j] = (fp[i] - fm[i]) / (hp + hm);
            }
        } else {
            let f0 = f0.get_or_insert_with(|| {
                let mut f = vec![0.0; m];
                model.eval(p, &mut f);
                evals += 1;
                f
            });
            let h = fd_step(p[j], f64::EPSILON.sqrt(), specs[j].upper);
            q[j] = p[j] + h;
            let h = q[j] - p[j]; // exactly representable step
            model.eval(&q, &mut fp);
            evals += 1;
            for i in 0..m {
                jac[i * np + j] = (fp[i] - f0[i]) / h;
            }
        }
        q[j] = p[j];
    }
    evals
}

/// Forward-difference step for a parameter at `p`, negative if a positive step would cross
/// the upper bound.
fn fd_step(p: f64, rel: f64, upper: Option<f64>) -> f64 {
    let h = if p == 0.0 { rel } else { rel * p.abs() };
    match upper {
        Some(u) if p + h > u => -h,
        _ => h,
    }
}

fn check_len(what: &'static str, expected: usize, actual: usize) -> Result<(), FitError> {
    if expected == actual {
        Ok(())
    } else {
        Err(FitError::DimensionMismatch {
            what,
            expected,
            actual,
        })
    }
}

/// Weight per point; NaN means "skip the point".
pub(crate) fn point_weights(weights: &Weights, n: usize) -> Result<Vec<f64>, FitError> {
    match weights {
        Weights::None => Ok(vec![1.0; n]),
        Weights::Sigma(s) => {
            check_len("weights", n, s.len())?;
            s.iter()
                .enumerate()
                .map(|(i, &s)| match s {
                    s if s.is_nan() => Ok(f64::NAN),
                    s if s <= 0.0 => Err(FitError::InvalidWeight { index: i }),
                    s => Ok(1.0 / (s * s)),
                })
                .collect()
        }
        Weights::Direct(w) => {
            check_len("weights", n, w.len())?;
            w.iter()
                .enumerate()
                .map(|(i, &w)| {
                    if w < 0.0 || w == f64::INFINITY {
                        Err(FitError::InvalidWeight { index: i })
                    } else {
                        Ok(w)
                    }
                })
                .collect()
        }
    }
}

/// The least-squares problem in internal (transformed, free-only) coordinates.
struct Inner<'a> {
    model: &'a dyn Model,
    y: &'a [f64],
    used: &'a [usize],
    sw: &'a [f64],
    free: &'a [usize],
    bounds: &'a [Bound],
    /// Full external parameter vector (fixed values included).
    p: Vec<f64>,
    f: Vec<f64>,
    jac: Vec<f64>,
    /// Whether the model still claims to have an analytic Jacobian.
    analytic: bool,
    fd_step: f64,
    extra_evals: usize,
}

impl Inner<'_> {
    fn set_internal(&mut self, u: &[f64]) {
        for ((&j, b), &u) in self.free.iter().zip(self.bounds).zip(u) {
            self.p[j] = b.to_external(u);
        }
    }

    fn upper(&self, k: usize) -> Option<f64> {
        match self.bounds[k] {
            Bound::Upper(h) | Bound::Both(_, h) => Some(h),
            _ => None,
        }
    }
}

impl minpack::Problem for Inner<'_> {
    fn m(&self) -> usize {
        self.used.len()
    }

    fn n(&self) -> usize {
        self.free.len()
    }

    fn residuals(&mut self, u: &[f64], fvec: &mut [f64]) -> bool {
        self.set_internal(u);
        self.model.eval(&self.p, &mut self.f);
        let mut finite = true;
        for (k, &i) in self.used.iter().enumerate() {
            fvec[k] = self.sw[k] * (self.f[i] - self.y[i]);
            finite &= fvec[k].is_finite();
        }
        finite
    }

    fn jacobian(&mut self, u: &[f64], fvec: &[f64], fjac: &mut [f64]) {
        self.set_internal(u);
        let m = self.used.len();
        let np = self.p.len();
        if self.analytic {
            self.analytic = self.model.jacobian(&self.p, &mut self.jac);
        }
        for (c, (&j, b)) in self.free.iter().zip(self.bounds).enumerate() {
            let dpdu = b.derivative(u[c]);
            let col = &mut fjac[c * m..(c + 1) * m];
            if self.analytic {
                for (k, &i) in self.used.iter().enumerate() {
                    col[k] = self.sw[k] * self.jac[i * np + j] * dpdu;
                }
            } else {
                let p0 = self.p[j];
                self.p[j] = p0 + fd_step(p0, self.fd_step, self.upper(c));
                let h = self.p[j] - p0;
                self.model.eval(&self.p, &mut self.f);
                self.extra_evals += 1;
                self.p[j] = p0;
                for (k, &i) in self.used.iter().enumerate() {
                    let r = self.sw[k] * (self.f[i] - self.y[i]);
                    col[k] = (r - fvec[k]) / h * dpdu;
                }
            }
        }
    }
}
