//! Built-in fit function library (FIT-04) with exact parameter derivatives and automatic
//! initial guesses.
//!
//! ```
//! use novaplot_analysis::fit::{FitOptions, Weights};
//! use novaplot_analysis::library::{by_id, fit_function};
//!
//! let x: Vec<f64> = (0..50).map(|i| i as f64 * 0.2).collect();
//! let y: Vec<f64> = x.iter().map(|x| 1.0 + 3.0 * (-x / 2.0).exp()).collect();
//! let f = by_id("ExpDec1").unwrap();
//! let r = fit_function(f, &x, &y, &Weights::None, &FitOptions::default()).unwrap();
//! assert!((r.params[2] - 2.0).abs() < 1e-8); // t1
//! ```
//!
//! # Conventions
//!
//! - Each model has a stable identifier and parameter names (for example, `Gauss` uses y0,
//!   xc, w and A). [`FitFunction::formula`] gives the parameterisation.
//! - The derivatives are exact: every model is written once, generically over a scalar type,
//!   and differentiated by forward-mode automatic differentiation.
//! - [`FitFunction::formula`] is in Novaplot formula syntax (`novaplot-expr`) and evaluates to
//!   the same values, except `Voigt`, whose `voigt(u, wG, wL)` (area-normalised Voigt profile
//!   by FWHMs) is not an expression built-in.

mod dual;
mod extra;
mod faddeeva;
mod functions;
mod guess;
mod surface;
mod units;

pub use self::units::ParamUnit;

pub use self::surface::{
    Poly2D, SurfaceFunction, fit_surface_function, poly2d_coefficients, poly2d_fit, surface_by_id,
    surface_functions,
};

use std::fmt;

use crate::fit::{FitError, FitOptions, FitResult, Model, ParamSpec, Weights, fit};

use self::dual::{Dual, Dual4, DualN, MAX_PARAMS, SMALL_PARAMS, Scalar};
use self::guess::Data;

/// Category of a built-in fit function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    /// Peaks: Gauss, Lorentz, Voigt, …
    Peak,
    /// Exponential decay, growth and association.
    Exponential,
    /// Sigmoidal and growth curves: Boltzmann, Logistic, Gompertz, Weibull.
    Growth,
    /// Power laws.
    Power,
    /// Straight line and polynomials.
    Polynomial,
    /// Periodic functions.
    Periodic,
    /// Statistical distribution shapes: LogNormal, Laplace, Extreme.
    Statistical,
    /// Rational functions.
    Rational,
    /// Pharmacology and kinetics: Hill, dose response, Michaelis–Menten.
    Pharmacology,
}

impl Category {
    /// All categories in display order.
    pub const ALL: [Category; 9] = [
        Category::Peak,
        Category::Exponential,
        Category::Growth,
        Category::Power,
        Category::Polynomial,
        Category::Periodic,
        Category::Statistical,
        Category::Rational,
        Category::Pharmacology,
    ];

    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            Category::Peak => "Peak Functions",
            Category::Exponential => "Exponential",
            Category::Growth => "Growth/Sigmoidal",
            Category::Power => "Power",
            Category::Polynomial => "Polynomial",
            Category::Periodic => "Periodic",
            Category::Statistical => "Statistics",
            Category::Rational => "Rational",
            Category::Pharmacology => "Pharmacology/Kinetics",
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Name, meaning and default bounds of one parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamInfo {
    /// Parameter name as used in the formula.
    pub name: &'static str,
    /// What the parameter means.
    pub description: &'static str,
    /// Default lower bound (e.g. 0 for widths).
    pub lower: Option<f64>,
    /// Default upper bound.
    pub upper: Option<f64>,
}

impl ParamInfo {
    const fn free(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description,
            lower: None,
            upper: None,
        }
    }

    const fn positive(name: &'static str, description: &'static str) -> Self {
        Self {
            lower: Some(0.0),
            ..Self::free(name, description)
        }
    }

    const fn range(name: &'static str, description: &'static str, lo: f64, hi: f64) -> Self {
        Self {
            lower: Some(lo),
            upper: Some(hi),
            ..Self::free(name, description)
        }
    }
}

/// A built-in fit function y = f(x; p).
#[derive(Clone, Copy)]
pub struct FitFunction {
    /// Unique function identifier (e.g. `"ExpDec1"`).
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Group.
    pub category: Category,
    /// The model in Novaplot formula syntax with variable `x` and the parameter names.
    pub formula: &'static str,
    /// One-sentence description, including the meaning of the shape parameters.
    pub description: &'static str,
    /// Parameters in order.
    pub params: &'static [ParamInfo],
    value: fn(f64, &[f64]) -> f64,
    dual: fn(f64, &[Dual]) -> Dual,
    /// The same model on the narrower dual numbers, for at most [`SMALL_PARAMS`] parameters.
    dual4: fn(f64, &[Dual4]) -> Dual4,
    guess: fn(&Data) -> Vec<f64>,
}

impl fmt::Debug for FitFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FitFunction")
            .field("id", &self.id)
            .field("formula", &self.formula)
            .finish_non_exhaustive()
    }
}

impl FitFunction {
    /// Whether this function is available only in the single-curve workbench.
    pub fn single_only(&self) -> bool {
        extra::FUNCTIONS.iter().any(|f| f.id == self.id)
    }

    /// Number of parameters.
    pub fn n_params(&self) -> usize {
        self.params.len()
    }

    /// Parameter names in order.
    pub fn param_names(&self) -> Vec<&'static str> {
        self.params.iter().map(|p| p.name).collect()
    }

    /// Model value at `x` for parameters `p` (len [`n_params`](Self::n_params)).
    pub fn eval(&self, x: f64, p: &[f64]) -> f64 {
        (self.value)(x, p)
    }

    /// Exact gradient ∂f/∂p at `x`, written to `out` (len n_params). Returns the value.
    pub fn gradient(&self, x: f64, p: &[f64], out: &mut [f64]) -> f64 {
        debug_assert!(p.len() <= MAX_PARAMS);
        if p.len() <= SMALL_PARAMS {
            gradient_with(self.dual4, x, p, out)
        } else {
            gradient_with(self.dual, x, p, out)
        }
    }

    /// Automatic initial parameter values from data. Non-finite points are skipped and x may
    /// be in any order. Always returns `n_params` finite values inside the default bounds.
    pub fn initial_guess(&self, x: &[f64], y: &[f64]) -> Vec<f64> {
        let d = Data::new(x, y);
        let mut g = if d.len() >= 2 {
            (self.guess)(&d)
        } else {
            Vec::new()
        };
        clamp_guess(&mut g, self.params);
        g
    }

    /// Initial guesses with the default bounds, ready for [`fit`].
    pub fn default_specs(&self, x: &[f64], y: &[f64]) -> Vec<ParamSpec> {
        self.initial_guess(x, y)
            .into_iter()
            .zip(self.params)
            .map(|(g, info)| ParamSpec::bounded(g, info.lower, info.upper))
            .collect()
    }
}

/// Resizes `g` to one value per parameter and makes every value finite and strictly inside
/// the default bounds of `params`.
fn clamp_guess(g: &mut Vec<f64>, params: &[ParamInfo]) {
    g.resize(params.len(), 1.0);
    for (v, info) in g.iter_mut().zip(params) {
        if !v.is_finite() {
            *v = 1.0;
        }
        match (info.lower, info.upper) {
            (Some(l), Some(u)) if !(*v > l && *v < u) => *v = 0.5 * (l + u),
            (Some(l), None) if *v <= l => *v = l + l.abs().max(1.0) * 1e-3,
            (None, Some(u)) if *v >= u => *v = u - u.abs().max(1.0) * 1e-3,
            _ => {}
        }
    }
}

/// Value and gradient of the model `dual` (instantiated on `DualN<N>`), see
/// [`FitFunction::gradient`].
fn gradient_with<const N: usize>(
    dual: fn(f64, &[DualN<N>]) -> DualN<N>,
    x: f64,
    p: &[f64],
    out: &mut [f64],
) -> f64 {
    let mut q = [DualN::<N>::c(0.0); N];
    for (j, (q, &v)) in q.iter_mut().zip(p).enumerate() {
        *q = DualN::var(v, j);
    }
    let r = dual(x, &q[..p.len()]);
    out[..p.len()].copy_from_slice(&r.d[..p.len()]);
    r.v
}

/// Points per thread below which [`for_chunks`] stays on the calling thread.
const PARALLEL_MIN_POINTS: usize = 32_768;

/// Calls `f(first_point, rows)` on consecutive chunks of `out`, which holds `width` values per
/// point, on several threads when there are many points. Every point is computed on its own,
/// so the result does not depend on how the points are split.
fn for_chunks(out: &mut [f64], width: usize, f: impl Fn(usize, &mut [f64]) + Sync) {
    let width = width.max(1);
    let n = out.len() / width;
    let threads = if n < 2 * PARALLEL_MIN_POINTS {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(1, |t| t.get())
            .min(n / PARALLEL_MIN_POINTS)
    };
    if threads <= 1 {
        f(0, out);
        return;
    }
    let per = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (k, chunk) in out.chunks_mut(per * width).enumerate() {
            let f = &f;
            s.spawn(move || f(k * per, chunk));
        }
    });
}

/// All built-in fit functions, grouped by category.
pub fn functions() -> &'static [FitFunction] {
    static ALL: std::sync::LazyLock<Vec<FitFunction>> = std::sync::LazyLock::new(|| {
        let mut all: Vec<_> = functions::FUNCTIONS
            .iter()
            .chain(extra::FUNCTIONS)
            .copied()
            .collect();
        all.sort_by_key(|f| Category::ALL.iter().position(|&c| c == f.category));
        all
    });
    &ALL
}

/// The function with the given id (case-insensitive), if any.
pub fn by_id(id: &str) -> Option<&'static FitFunction> {
    functions().iter().find(|f| f.id.eq_ignore_ascii_case(id))
}

/// A library function evaluated at fixed x values, for [`fit`] and
/// [`bands`](crate::fit::bands).
#[derive(Clone, Copy, Debug)]
pub struct LibraryModel<'a> {
    f: &'a FitFunction,
    x: &'a [f64],
}

impl<'a> LibraryModel<'a> {
    /// The model `f` at the points `x`.
    pub fn new(f: &'a FitFunction, x: &'a [f64]) -> Self {
        Self { f, x }
    }
}

impl Model for LibraryModel<'_> {
    fn n_params(&self) -> usize {
        self.f.n_params()
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for_chunks(out, 1, |first, out| {
            for (o, &x) in out.iter_mut().zip(&self.x[first..]) {
                *o = self.f.eval(x, p);
            }
        });
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.f.n_params();
        for_chunks(jac, np, |first, jac| {
            for (row, &x) in jac.chunks_mut(np).zip(&self.x[first..]) {
                self.f.gradient(x, p, row);
            }
        });
        true
    }
}

/// Fits `f` to (x, y) starting from the automatic guesses and default bounds. Points with a
/// non-finite x or y are skipped.
pub fn fit_function(
    f: &FitFunction,
    x: &[f64],
    y: &[f64],
    weights: &Weights,
    opts: &FitOptions,
) -> Result<FitResult, FitError> {
    if x.len() != y.len() {
        return Err(FitError::DimensionMismatch {
            what: "y",
            expected: x.len(),
            actual: y.len(),
        });
    }
    let specs = f.default_specs(x, y);
    // Points with a non-finite x are skipped like points with a NaN y.
    let y: Vec<f64> = x
        .iter()
        .zip(y)
        .map(|(x, &y)| if x.is_finite() { y } else { f64::NAN })
        .collect();
    fit(&LibraryModel::new(f, x), &y, weights, &specs, opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parameters inside the default bounds, varied per function and index.
    fn params(f: &FitFunction) -> Vec<f64> {
        f.params
            .iter()
            .enumerate()
            .map(|(j, info)| match (info.lower, info.upper) {
                (Some(l), Some(u)) => l + (u - l) * (0.3 + 0.1 * j as f64),
                (Some(l), None) => l + 0.7 + 0.2 * j as f64,
                _ => 0.4 + 0.3 * j as f64,
            })
            .collect()
    }

    #[test]
    fn narrow_dual_numbers_give_identical_gradients() {
        for f in functions().iter().filter(|f| f.n_params() <= SMALL_PARAMS) {
            let p = params(f);
            for x in [-2.5, -0.3, 0.0, 0.7, 1.9, 4.2] {
                let (mut g4, mut g8) = ([0.0; MAX_PARAMS], [0.0; MAX_PARAMS]);
                let v4 = gradient_with(f.dual4, x, &p, &mut g4);
                let v8 = gradient_with(f.dual, x, &p, &mut g8);
                assert_eq!(v4.to_bits(), v8.to_bits(), "{} at {x}", f.id);
                for (a, b) in g4.iter().zip(&g8) {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{} at {x}: {g4:?} vs {g8:?}",
                        f.id
                    );
                }
            }
        }
    }

    #[test]
    fn threaded_model_matches_point_by_point() {
        let n = 5 * PARALLEL_MIN_POINTS + 17;
        let x: Vec<f64> = (0..n).map(|i| -3.0 + 6.0 * i as f64 / n as f64).collect();
        for id in ["Gauss", "Voigt", "Poly4", "ExpDec3"] {
            let f = by_id(id).unwrap();
            let p = params(f);
            let np = f.n_params();
            let model = LibraryModel::new(f, &x);
            let mut values = vec![0.0; n];
            model.eval(&p, &mut values);
            let mut jac = vec![0.0; n * np];
            assert!(model.jacobian(&p, &mut jac));
            let mut g = vec![0.0; np];
            for (i, &xi) in x.iter().enumerate() {
                assert_eq!(values[i].to_bits(), f.eval(xi, &p).to_bits(), "{id} at {i}");
                f.gradient(xi, &p, &mut g);
                for (a, b) in jac[i * np..(i + 1) * np].iter().zip(&g) {
                    assert_eq!(a.to_bits(), b.to_bits(), "{id} at {i}");
                }
            }
        }
    }
}
