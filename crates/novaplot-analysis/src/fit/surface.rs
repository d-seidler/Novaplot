//! Surface fitting z = f(x, y; p) (WP-406).
//!
//! A [`SurfaceModel`] is evaluated at scattered (or flattened gridded, see [`grid_points`])
//! points by the adapter [`SurfacePoints`], which turns it into the 1-D [`Model`] of the
//! Levenberg–Marquardt engine by indexing the points. [`fit_surface`] runs [`fit`] and returns
//! the usual [`FitResult`] (parameters ± errors, χ², R², residuals, AIC/BIC) together with the
//! fitted values and the data extent, from which [`SurfaceFit::grid`] evaluates the fitted
//! surface on a regular grid for plotting.
//!
//! Points with a non-finite x or y are skipped like points with a NaN z.

use super::{
    FitError, FitOptions, FitResult, Model, ParamSpec, Weights, check_len, fit_with_progress,
};

/// A surface model z = f(x, y; p).
pub trait SurfaceModel {
    /// Number of parameters p.
    fn n_params(&self) -> usize;
    /// Model value at (x, y) for parameters p.
    fn eval(&self, x: f64, y: f64, p: &[f64]) -> f64;
    /// Gradient ∂f/∂p at (x, y), written to `out` (len n_params). Return false if not
    /// available; the engine then uses finite differences.
    fn gradient(&self, x: f64, y: f64, p: &[f64], out: &mut [f64]) -> bool {
        let _ = (x, y, p, out);
        false
    }
}

/// A [`SurfaceModel`] evaluated at fixed points (xᵢ, yᵢ): the 1-D [`Model`] for [`fit`] and
/// [`bands`](super::bands).
#[derive(Clone, Copy)]
pub struct SurfacePoints<'a> {
    model: &'a dyn SurfaceModel,
    x: &'a [f64],
    y: &'a [f64],
}

impl<'a> SurfacePoints<'a> {
    /// The model at the points (x[i], y[i]); `x` and `y` must have the same length.
    pub fn new(model: &'a dyn SurfaceModel, x: &'a [f64], y: &'a [f64]) -> Self {
        debug_assert_eq!(x.len(), y.len());
        Self { model, x, y }
    }
}

impl Model for SurfacePoints<'_> {
    fn n_params(&self) -> usize {
        self.model.n_params()
    }

    fn n_points(&self) -> usize {
        self.x.len().min(self.y.len())
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for ((o, &x), &y) in out.iter_mut().zip(self.x).zip(self.y) {
            *o = self.model.eval(x, y, p);
        }
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.model.n_params();
        if np == 0 {
            return true;
        }
        for ((row, &x), &y) in jac.chunks_mut(np).zip(self.x).zip(self.y) {
            if !self.model.gradient(x, y, p, row) {
                return false;
            }
        }
        true
    }
}

/// Result of a surface fit.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceFit {
    /// Parameters, errors and statistics; `residuals` are zᵢ − f(xᵢ, yᵢ) for all points.
    pub result: FitResult,
    /// Fitted values f(xᵢ, yᵢ) at the data points (NaN where x or y is not finite).
    pub fitted: Vec<f64>,
    /// Range (min, max) of the finite x values of the data.
    pub x_range: (f64, f64),
    /// Range (min, max) of the finite y values of the data.
    pub y_range: (f64, f64),
}

impl SurfaceFit {
    /// The fitted surface on an `nx × ny` grid spanning the data extent.
    pub fn grid(&self, model: &dyn SurfaceModel, nx: usize, ny: usize) -> SurfaceGrid {
        surface_grid(
            model,
            &self.result.params,
            self.x_range,
            self.y_range,
            nx,
            ny,
        )
    }
}

/// Values of a surface on a regular grid.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceGrid {
    /// Grid x coordinates (columns), ascending.
    pub x: Vec<f64>,
    /// Grid y coordinates (rows), ascending.
    pub y: Vec<f64>,
    /// Values, row-major `y.len() × x.len()`: `z[j * x.len() + i]` is at (x[i], y[j]).
    pub z: Vec<f64>,
}

impl SurfaceGrid {
    /// Value at column `i`, row `j`.
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.z[j * self.x.len() + i]
    }
}

/// `n` equally spaced values from `lo` to `hi` (one value `lo` if n = 1).
fn linspace((lo, hi): (f64, f64), n: usize) -> Vec<f64> {
    match n {
        0 => Vec::new(),
        1 => vec![lo],
        _ => (0..n)
            .map(|k| {
                if k == n - 1 {
                    hi
                } else {
                    lo + (hi - lo) * k as f64 / (n - 1) as f64
                }
            })
            .collect(),
    }
}

/// Evaluates `model` with parameters `p` on an `nx × ny` grid over the given ranges.
pub fn surface_grid(
    model: &dyn SurfaceModel,
    p: &[f64],
    x_range: (f64, f64),
    y_range: (f64, f64),
    nx: usize,
    ny: usize,
) -> SurfaceGrid {
    let x = linspace(x_range, nx);
    let y = linspace(y_range, ny);
    let z = y
        .iter()
        .flat_map(|&yv| x.iter().map(move |&xv| (xv, yv)))
        .map(|(xv, yv)| model.eval(xv, yv, p))
        .collect();
    SurfaceGrid { x, y, z }
}

/// Point lists (x, y, z) of equal length.
pub type XyzPoints = (Vec<f64>, Vec<f64>, Vec<f64>);

/// Flattens gridded data (columns `xs`, rows `ys`, values `z` row-major `ys.len() × xs.len()`)
/// into point lists (x, y, z) for [`fit_surface`].
pub fn grid_points(xs: &[f64], ys: &[f64], z: &[f64]) -> Result<XyzPoints, FitError> {
    check_len("z", xs.len() * ys.len(), z.len())?;
    let x = ys.iter().flat_map(|_| xs.iter().copied()).collect();
    let y = ys
        .iter()
        .flat_map(|&y| std::iter::repeat_n(y, xs.len()))
        .collect();
    Ok((x, y, z.to_vec()))
}

/// Range (min, max) of the finite values (NaN, NaN if there are none).
pub(crate) fn finite_range(v: &[f64]) -> (f64, f64) {
    v.iter()
        .filter(|v| v.is_finite())
        .fold((f64::NAN, f64::NAN), |(lo, hi), &v| (lo.min(v), hi.max(v)))
}

/// Fits `model` to the points (xᵢ, yᵢ, zᵢ). See the module documentation of
/// [`fit`](super) for weights, bounds and the statistics.
pub fn fit_surface(
    model: &dyn SurfaceModel,
    x: &[f64],
    y: &[f64],
    z: &[f64],
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
) -> Result<SurfaceFit, FitError> {
    fit_surface_with_progress(model, (x, y, z), weights, params, opts, None)
}

/// Fits XYZ points as in [`fit_surface`], reporting solver progress.
pub fn fit_surface_with_progress(
    model: &dyn SurfaceModel,
    (x, y, z): (&[f64], &[f64], &[f64]),
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<SurfaceFit, FitError> {
    check_len("y", x.len(), y.len())?;
    check_len("z", x.len(), z.len())?;
    let zs: Vec<f64> = x
        .iter()
        .zip(y)
        .zip(z)
        .map(|((x, y), &z)| {
            if x.is_finite() && y.is_finite() {
                z
            } else {
                f64::NAN
            }
        })
        .collect();
    let points = SurfacePoints::new(model, x, y);
    let mut result = fit_with_progress(&points, &zs, weights, params, opts, progress)?;
    let mut fitted = vec![0.0; x.len()];
    points.eval(&result.params, &mut fitted);
    // Residuals refer to the original z (the engine saw NaN for skipped points).
    for (i, (f, r)) in fitted.iter_mut().zip(&mut result.residuals).enumerate() {
        if !(x[i].is_finite() && y[i].is_finite()) {
            *f = f64::NAN;
        }
        *r = z[i] - *f;
    }
    Ok(SurfaceFit {
        result,
        fitted,
        x_range: finite_range(x),
        y_range: finite_range(y),
    })
}
