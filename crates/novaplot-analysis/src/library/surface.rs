//! Built-in surface functions z = f(x, y; p) with exact derivatives and automatic initial
//! guesses (WP-406), and the 2-D polynomial [`Poly2D`] with its linear least-squares path.
//!
//! ```
//! use novaplot_analysis::fit::{FitOptions, Weights};
//! use novaplot_analysis::library::{fit_surface_function, surface_by_id};
//!
//! let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
//! for i in 0..10 {
//!     for j in 0..10 {
//!         let (u, v) = (i as f64, j as f64);
//!         x.push(u);
//!         y.push(v);
//!         z.push(1.0 + 2.0 * u - 0.5 * v);
//!     }
//! }
//! let f = surface_by_id("Plane").unwrap();
//! let r = fit_surface_function(f, &x, &y, &z, &Weights::None, &FitOptions::default()).unwrap();
//! assert!((r.result.params[1] - 2.0).abs() < 1e-10); // a
//! ```

use std::f64::consts::{FRAC_PI_2, LN_2};
use std::fmt;

use faer::Mat;

use super::dual::{Dual, MAX_PARAMS, Scalar};
use super::guess::lstsq;
use super::{ParamInfo, clamp_guess};
use crate::fit::surface::finite_range;
use crate::fit::{
    FitError, FitOptions, ParamSpec, SurfaceFit, SurfaceModel, Weights, fit_surface, point_weights,
};

/// A built-in surface function z = f(x, y; p).
pub struct SurfaceFunction {
    /// Identifier (e.g. `"Gauss2D"`). Unique.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// The model in Novaplot formula syntax with variables `x`, `y` and the parameter names.
    pub formula: &'static str,
    /// One-sentence description, including the meaning of the shape parameters.
    pub description: &'static str,
    /// Parameters in order.
    pub params: &'static [ParamInfo],
    value: fn(f64, f64, &[f64]) -> f64,
    dual: fn(f64, f64, &[Dual]) -> Dual,
    guess: fn(&Points) -> Vec<f64>,
}

impl fmt::Debug for SurfaceFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SurfaceFunction")
            .field("id", &self.id)
            .field("formula", &self.formula)
            .finish_non_exhaustive()
    }
}

impl SurfaceFunction {
    /// Number of parameters.
    pub fn n_params(&self) -> usize {
        self.params.len()
    }

    /// Parameter names in order.
    pub fn param_names(&self) -> Vec<&'static str> {
        self.params.iter().map(|p| p.name).collect()
    }

    /// Automatic initial parameter values from XYZ data (scattered or flattened gridded).
    /// Non-finite points are skipped. Always returns `n_params` finite values inside the
    /// default bounds.
    pub fn initial_guess(&self, x: &[f64], y: &[f64], z: &[f64]) -> Vec<f64> {
        let d = Points::new(x, y, z);
        let mut g = if d.len() >= self.n_params().max(3) {
            (self.guess)(&d)
        } else {
            Vec::new()
        };
        clamp_guess(&mut g, self.params);
        g
    }

    /// Initial guesses with the default bounds, ready for [`fit_surface`].
    pub fn default_specs(&self, x: &[f64], y: &[f64], z: &[f64]) -> Vec<ParamSpec> {
        self.initial_guess(x, y, z)
            .into_iter()
            .zip(self.params)
            .map(|(g, info)| ParamSpec::bounded(g, info.lower, info.upper))
            .collect()
    }
}

impl SurfaceModel for SurfaceFunction {
    fn n_params(&self) -> usize {
        self.params.len()
    }

    fn eval(&self, x: f64, y: f64, p: &[f64]) -> f64 {
        (self.value)(x, y, p)
    }

    fn gradient(&self, x: f64, y: f64, p: &[f64], out: &mut [f64]) -> bool {
        debug_assert!(p.len() <= MAX_PARAMS);
        let mut q = [Dual::c(0.0); MAX_PARAMS];
        for (j, (q, &v)) in q.iter_mut().zip(p).enumerate() {
            *q = Dual::var(v, j);
        }
        let r = (self.dual)(x, y, &q[..p.len()]);
        out[..p.len()].copy_from_slice(&r.d[..p.len()]);
        true
    }
}

/// All built-in surface functions.
pub fn surface_functions() -> &'static [SurfaceFunction] {
    SURFACES
}

/// The surface function with the given id (case-insensitive), if any.
pub fn surface_by_id(id: &str) -> Option<&'static SurfaceFunction> {
    SURFACES.iter().find(|f| f.id.eq_ignore_ascii_case(id))
}

/// Fits `f` to the points (x, y, z) starting from the automatic guesses and default bounds.
/// Points with a non-finite coordinate are skipped.
pub fn fit_surface_function(
    f: &SurfaceFunction,
    x: &[f64],
    y: &[f64],
    z: &[f64],
    weights: &Weights,
    opts: &FitOptions,
) -> Result<SurfaceFit, FitError> {
    if x.len() != y.len() || x.len() != z.len() {
        return Err(FitError::DimensionMismatch {
            what: if x.len() != y.len() { "y" } else { "z" },
            expected: x.len(),
            actual: if x.len() != y.len() { y.len() } else { z.len() },
        });
    }
    let specs = f.default_specs(x, y, z);
    fit_surface(f, x, y, z, weights, &specs, opts)
}

// ------------------------------------------------------------------------------- Poly2D

/// The 2-D polynomial of total degree `order`: z = Σ c_ij xⁱ yʲ over i + j ≤ order.
///
/// The coefficients are ordered by total degree, then by falling power of x:
/// c00, c10, c01, c20, c11, c02, c30, … ((order + 1)(order + 2)/2 parameters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Poly2D {
    /// Total degree.
    pub order: usize,
}

impl Poly2D {
    /// The polynomial of total degree `order`.
    pub fn new(order: usize) -> Self {
        Self { order }
    }

    /// Exponents (i, j) of xⁱ yʲ for each coefficient, in parameter order.
    pub fn exponents(&self) -> Vec<(usize, usize)> {
        (0..=self.order)
            .flat_map(|d| (0..=d).map(move |j| (d - j, j)))
            .collect()
    }

    /// Coefficient names `c{i}{j}` (`c{i}_{j}` from order 10 on), in parameter order.
    pub fn param_names(&self) -> Vec<String> {
        self.exponents()
            .into_iter()
            .map(|(i, j)| {
                if self.order < 10 {
                    format!("c{i}{j}")
                } else {
                    format!("c{i}_{j}")
                }
            })
            .collect()
    }

    /// Writes the monomials xⁱ yʲ in parameter order to `out`.
    fn monomials(&self, x: f64, y: f64, out: &mut [f64]) {
        let mut k = 0;
        for d in 0..=self.order {
            for j in 0..=d {
                out[k] = x.powi((d - j) as i32) * y.powi(j as i32);
                k += 1;
            }
        }
    }
}

impl SurfaceModel for Poly2D {
    fn n_params(&self) -> usize {
        (self.order + 1) * (self.order + 2) / 2
    }

    fn eval(&self, x: f64, y: f64, p: &[f64]) -> f64 {
        let mut m = vec![0.0; self.n_params()];
        self.monomials(x, y, &mut m);
        m.iter().zip(p).map(|(m, c)| m * c).sum()
    }

    fn gradient(&self, x: f64, y: f64, _p: &[f64], out: &mut [f64]) -> bool {
        self.monomials(x, y, out);
        true
    }
}

/// Weighted linear least-squares coefficients of [`Poly2D`] of the given order (SVD of the
/// column-scaled design matrix; rank-deficient directions get the minimum-norm solution).
/// Points with a non-finite coordinate or a skipped weight (see [`crate::fit`]) are left out.
pub fn poly2d_coefficients(
    order: usize,
    x: &[f64],
    y: &[f64],
    z: &[f64],
    weights: &Weights,
) -> Result<Vec<f64>, FitError> {
    let poly = Poly2D::new(order);
    let k = poly.n_params();
    for (what, v) in [("y", y), ("z", z)] {
        if v.len() != x.len() {
            return Err(FitError::DimensionMismatch {
                what,
                expected: x.len(),
                actual: v.len(),
            });
        }
    }
    let w = point_weights(weights, x.len())?;
    let used: Vec<usize> = (0..x.len())
        .filter(|&i| {
            x[i].is_finite()
                && y[i].is_finite()
                && z[i].is_finite()
                && w[i] > 0.0
                && w[i].is_finite()
        })
        .collect();
    let m = used.len();
    if m < k {
        return Err(FitError::NotEnoughData {
            points: m,
            params: k,
        });
    }
    let mut a = Mat::<f64>::zeros(m, k);
    let mut b = vec![0.0; m];
    let mut row = vec![0.0; k];
    for (r, &i) in used.iter().enumerate() {
        let sw = w[i].sqrt();
        poly.monomials(x[i], y[i], &mut row);
        for (c, v) in row.iter().enumerate() {
            a[(r, c)] = sw * v;
        }
        b[r] = sw * z[i];
    }
    let norms: Vec<f64> = (0..k)
        .map(|c| (0..m).map(|r| a[(r, c)].powi(2)).sum::<f64>().sqrt())
        .collect();
    for (c, &n) in norms.iter().enumerate() {
        for r in 0..m {
            a[(r, c)] = if n > 0.0 { a[(r, c)] / n } else { 0.0 };
        }
    }
    let svd = a
        .thin_svd()
        .map_err(|e| FitError::Numerical(format!("SVD failed: {e:?}")))?;
    let (u, s, v) = (svd.U(), svd.S().column_vector(), svd.V());
    let s_max = (0..s.nrows()).map(|i| s[i]).fold(0.0_f64, f64::max);
    let tol = m.max(k) as f64 * f64::EPSILON * s_max;
    let mut coef = vec![0.0; k];
    for i in 0..s.nrows() {
        if s[i] > tol && s_max > 0.0 {
            let ub: f64 = (0..m).map(|r| u[(r, i)] * b[r]).sum::<f64>() / s[i];
            for (c, coef) in coef.iter_mut().enumerate() {
                *coef += v[(c, i)] * ub;
            }
        }
    }
    for (c, n) in coef.iter_mut().zip(&norms) {
        *c = if *n > 0.0 { *c / n } else { 0.0 };
    }
    Ok(coef)
}

/// Fits [`Poly2D`] of the given order by linear least squares ([`poly2d_coefficients`]) and
/// computes errors and statistics with the fit engine, started at that solution.
pub fn poly2d_fit(
    order: usize,
    x: &[f64],
    y: &[f64],
    z: &[f64],
    weights: &Weights,
    opts: &FitOptions,
) -> Result<SurfaceFit, FitError> {
    let coef = poly2d_coefficients(order, x, y, z, weights)?;
    let specs: Vec<ParamSpec> = coef.iter().map(|&c| ParamSpec::free(c)).collect();
    fit_surface(&Poly2D::new(order), x, y, z, weights, &specs, opts)
}

// ------------------------------------------------------------------------------- table

const fn free(n: &'static str, d: &'static str) -> ParamInfo {
    ParamInfo::free(n, d)
}
const fn pos(n: &'static str, d: &'static str) -> ParamInfo {
    ParamInfo::positive(n, d)
}

const Z0: ParamInfo = free("z0", "Offset (baseline).");
const AMP: ParamInfo = free("A", "Amplitude (height above z0).");
const XC: ParamInfo = free("xc", "Centre in x.");
const YC: ParamInfo = free("yc", "Centre in y.");

macro_rules! surface {
    ($id:literal, $name:literal, $model:ident, $guess:ident, $formula:literal, $desc:literal,
     [$($p:expr),* $(,)?]) => {
        SurfaceFunction {
            id: $id,
            name: $name,
            formula: $formula,
            description: $desc,
            params: &[$($p),*],
            value: $model::<f64>,
            dual: $model::<Dual>,
            guess: $guess,
        }
    };
}

static SURFACES: &[SurfaceFunction] = &[
    surface!(
        "Plane",
        "Plane",
        plane,
        guess_plane,
        "z0 + a*x + b*y",
        "Plane with offset z0 and slopes a (in x) and b (in y).",
        [Z0, free("a", "Slope in x."), free("b", "Slope in y.")]
    ),
    surface!(
        "Paraboloid",
        "Paraboloid",
        paraboloid,
        guess_paraboloid,
        "z0 + a*(x - xc)^2 + b*(y - yc)^2",
        "Axis-parallel elliptic or hyperbolic paraboloid with vertex (xc, yc, z0) and \
         curvatures a, b.",
        [
            Z0,
            XC,
            YC,
            free("a", "Curvature in x."),
            free("b", "Curvature in y.")
        ]
    ),
    surface!(
        "Gauss2D",
        "Gaussian 2D",
        gauss2d,
        guess_gauss2d,
        "z0 + A*exp(-(x - xc)^2/(2*w1^2) - (y - yc)^2/(2*w2^2))",
        "Axis-parallel 2-D Gaussian peak; w1, w2 are the standard deviations in x and y.",
        [
            Z0,
            AMP,
            XC,
            pos("w1", "Standard deviation in x."),
            YC,
            pos("w2", "Standard deviation in y.")
        ]
    ),
    surface!(
        "Gauss2DRot",
        "Gaussian 2D (rotated)",
        gauss2d_rot,
        guess_gauss2d_rot,
        "z0 + A*exp(-((x - xc)*cos(theta) + (y - yc)*sin(theta))^2/(2*w1^2) \
         - ((y - yc)*cos(theta) - (x - xc)*sin(theta))^2/(2*w2^2))",
        "2-D Gaussian peak with principal axes rotated by theta (radians, counter-clockwise \
         from the x axis); w1, w2 are the standard deviations along the rotated axes. The \
         guess puts the major axis on w1.",
        [
            Z0,
            AMP,
            XC,
            YC,
            pos("w1", "Standard deviation along the first principal axis."),
            pos("w2", "Standard deviation along the second principal axis."),
            free(
                "theta",
                "Rotation angle of the first principal axis in radians."
            )
        ]
    ),
    surface!(
        "Lorentz2D",
        "Lorentzian 2D",
        lorentz2d,
        guess_lorentz2d,
        "z0 + A/(1 + 4*((x - xc)/w1)^2 + 4*((y - yc)/w2)^2)",
        "Axis-parallel 2-D Lorentzian peak; w1, w2 are the full widths at half maximum in x \
         and y.",
        [
            Z0,
            AMP,
            XC,
            pos("w1", "Full width at half maximum in x."),
            YC,
            pos("w2", "Full width at half maximum in y.")
        ]
    ),
    surface!(
        "Exp2D",
        "Exponential 2D",
        exp2d,
        guess_exp2d,
        "z0 + A*exp(kx*x + ky*y)",
        "Exponential surface with offset z0, amplitude A at the origin and rates kx, ky.",
        [
            Z0,
            free("A", "Amplitude at x = y = 0."),
            free("kx", "Rate in x."),
            free("ky", "Rate in y.")
        ]
    ),
];

// ------------------------------------------------------------------------------- models

fn plane<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    p[0] + p[1] * x + p[2] * y
}

fn paraboloid<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    let (u, v) = (-p[1] + x, -p[2] + y);
    p[0] + p[3] * u * u + p[4] * v * v
}

fn gauss2d<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    let u = (-p[2] + x) / p[3];
    let v = (-p[4] + y) / p[5];
    p[0] + p[1] * ((u * u + v * v) * -0.5).exp()
}

fn gauss2d_rot<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    let (dx, dy) = (-p[2] + x, -p[3] + y);
    let (s, c) = (p[6].sin(), (p[6] + FRAC_PI_2).sin());
    let u = (dx * c + dy * s) / p[4];
    let v = (dy * c - dx * s) / p[5];
    p[0] + p[1] * ((u * u + v * v) * -0.5).exp()
}

fn lorentz2d<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    let u = (-p[2] + x) / p[3];
    let v = (-p[4] + y) / p[5];
    p[0] + p[1] / ((u * u + v * v) * 4.0 + 1.0)
}

fn exp2d<T: Scalar>(x: f64, y: f64, p: &[T]) -> T {
    p[0] + p[1] * (p[2] * x + p[3] * y).exp()
}

// ------------------------------------------------------------------------------- guesses

/// Finite XYZ points for the initial guesses.
struct Points {
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
}

impl Points {
    fn new(x: &[f64], y: &[f64], z: &[f64]) -> Self {
        let mut d = Points {
            x: Vec::new(),
            y: Vec::new(),
            z: Vec::new(),
        };
        for ((&x, &y), &z) in x.iter().zip(y).zip(z) {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                d.x.push(x);
                d.y.push(y);
                d.z.push(z);
            }
        }
        d
    }

    fn len(&self) -> usize {
        self.z.len()
    }

    /// Extent of x and y (1 if degenerate).
    fn spans(&self) -> (f64, f64) {
        let span = |v: &[f64]| {
            let (lo, hi) = finite_range(v);
            if hi > lo { hi - lo } else { 1.0 }
        };
        (span(&self.x), span(&self.y))
    }
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn guess_plane(d: &Points) -> Vec<f64> {
    let ones = vec![1.0; d.len()];
    lstsq(&[ones, d.x.clone(), d.y.clone()], &d.z)
        .map(|(c, _)| c)
        .unwrap_or_else(|| vec![mean(&d.z), 0.0, 0.0])
}

fn guess_paraboloid(d: &Points) -> Vec<f64> {
    let cols = [
        vec![1.0; d.len()],
        d.x.clone(),
        d.y.clone(),
        d.x.iter().map(|x| x * x).collect(),
        d.y.iter().map(|y| y * y).collect(),
    ];
    let Some((c, _)) = lstsq(&cols, &d.z) else {
        return vec![mean(&d.z), mean(&d.x), mean(&d.y), 0.0, 0.0];
    };
    let vertex = |lin: f64, quad: f64, fallback: f64| {
        let v = -lin / (2.0 * quad);
        if v.is_finite() { v } else { fallback }
    };
    let xc = vertex(c[1], c[3], mean(&d.x));
    let yc = vertex(c[2], c[4], mean(&d.y));
    let z0 = c[0] + c[1] * xc + c[2] * yc + c[3] * xc * xc + c[4] * yc * yc;
    vec![z0, xc, yc, c[3], c[4]]
}

/// Moments of a single peak: offset, amplitude, centre and the covariance (sxx, syy, sxy) of
/// the region above half maximum.
struct PeakMoments {
    z0: f64,
    amp: f64,
    xc: f64,
    yc: f64,
    sxx: f64,
    syy: f64,
    sxy: f64,
}

/// The peak direction is the one where the extreme lies farther from the median; the offset
/// is the opposite extreme. The centre and covariance are the unweighted moments of the points
/// beyond half maximum, the ellipse whose semi-axes are 2√λ for the eigenvalues λ.
fn peak_moments(d: &Points) -> PeakMoments {
    let mut s = d.z.clone();
    s.sort_by(f64::total_cmp);
    let (lo, hi, med) = (s[0], s[s.len() - 1], s[s.len() / 2]);
    let up = hi - med >= med - lo;
    let (z0, top) = if up { (lo, hi) } else { (hi, lo) };
    let amp = top - z0;
    let ipk =
        d.z.iter()
            .enumerate()
            .max_by(|a, b| ((a.1 - z0) / amp).total_cmp(&((b.1 - z0) / amp)))
            .map_or(0, |(i, _)| i);
    let region: Vec<usize> = (0..d.len())
        .filter(|&i| (d.z[i] - z0) / amp >= 0.5)
        .collect();
    let (sx, sy) = d.spans();
    if region.len() < 3 {
        return PeakMoments {
            z0,
            amp,
            xc: d.x[ipk],
            yc: d.y[ipk],
            sxx: (sx / 10.0).powi(2),
            syy: (sy / 10.0).powi(2),
            sxy: 0.0,
        };
    }
    let n = region.len() as f64;
    let xc = region.iter().map(|&i| d.x[i]).sum::<f64>() / n;
    let yc = region.iter().map(|&i| d.y[i]).sum::<f64>() / n;
    let m = |f: &dyn Fn(usize) -> f64| region.iter().map(|&i| f(i)).sum::<f64>() / n;
    let mut sxx = m(&|i| (d.x[i] - xc).powi(2));
    let mut syy = m(&|i| (d.y[i] - yc).powi(2));
    let sxy = m(&|i| (d.x[i] - xc) * (d.y[i] - yc));
    // A region one grid line wide has zero variance in one direction.
    if sxx <= 0.0 {
        sxx = (sx / 100.0).powi(2);
    }
    if syy <= 0.0 {
        syy = (sy / 100.0).powi(2);
    }
    PeakMoments {
        z0,
        amp,
        xc,
        yc,
        sxx,
        syy,
        sxy,
    }
}

/// σ of a Gaussian whose half-maximum ellipse has the variance `var` along an axis:
/// semi-axis 2√var = σ√(2 ln 2).
fn gauss_sigma(var: f64) -> f64 {
    2.0 * var.sqrt() / (2.0 * LN_2).sqrt()
}

fn guess_gauss2d(d: &Points) -> Vec<f64> {
    let m = peak_moments(d);
    vec![
        m.z0,
        m.amp,
        m.xc,
        gauss_sigma(m.sxx),
        m.yc,
        gauss_sigma(m.syy),
    ]
}

fn guess_gauss2d_rot(d: &Points) -> Vec<f64> {
    let m = peak_moments(d);
    let theta = 0.5 * (2.0 * m.sxy).atan2(m.sxx - m.syy);
    let mean = 0.5 * (m.sxx + m.syy);
    let r = (0.25 * (m.sxx - m.syy).powi(2) + m.sxy * m.sxy).sqrt();
    let minor = (mean - r).max(1e-3 * (mean + r));
    vec![
        m.z0,
        m.amp,
        m.xc,
        m.yc,
        gauss_sigma(mean + r),
        gauss_sigma(minor),
        theta,
    ]
}

fn guess_lorentz2d(d: &Points) -> Vec<f64> {
    let m = peak_moments(d);
    // Half maximum at a semi-axis of w/2.
    vec![
        m.z0,
        m.amp,
        m.xc,
        4.0 * m.sxx.sqrt(),
        m.yc,
        4.0 * m.syy.sqrt(),
    ]
}

/// Grid search over the rates (variable projection: z0 and A by linear least squares for each
/// pair of rates) in centred coordinates, rates up to ±10 per data extent.
fn guess_exp2d(d: &Points) -> Vec<f64> {
    let (xm, ym) = (mean(&d.x), mean(&d.y));
    let (sx, sy) = d.spans();
    let ones = vec![1.0; d.len()];
    let mut best: Option<(f64, [f64; 4])> = None;
    for a in -20..=20 {
        for b in -20..=20 {
            if a == 0 && b == 0 {
                continue;
            }
            let (kx, ky) = (0.5 * a as f64 / sx, 0.5 * b as f64 / sy);
            let e: Vec<f64> =
                d.x.iter()
                    .zip(&d.y)
                    .map(|(x, y)| (kx * (x - xm) + ky * (y - ym)).exp())
                    .collect();
            if let Some((c, rss)) = lstsq(&[ones.clone(), e], &d.z)
                && best.is_none_or(|(r, _)| rss < r)
            {
                best = Some((rss, [c[0], c[1], kx, ky]));
            }
        }
    }
    match best {
        Some((_, [z0, a, kx, ky])) => vec![z0, a * (-kx * xm - ky * ym).exp(), kx, ky],
        None => vec![mean(&d.z), 1.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_gradients_match_finite_differences() {
        let p_for = |f: &SurfaceFunction| -> Vec<f64> {
            (0..f.n_params()).map(|j| 0.6 + 0.15 * j as f64).collect()
        };
        for (k, f) in SURFACES.iter().enumerate() {
            assert!(SURFACES[k + 1..].iter().all(|g| g.id != f.id), "{}", f.id);
            assert!(f.n_params() <= MAX_PARAMS);
            let p = p_for(f);
            for (x, y) in [(0.3, -0.2), (1.1, 0.9), (-0.7, 1.4)] {
                let mut g = vec![0.0; f.n_params()];
                assert!(f.gradient(x, y, &p, &mut g));
                for j in 0..f.n_params() {
                    let h = 1e-6;
                    let (mut a, mut b) = (p.clone(), p.clone());
                    a[j] += h;
                    b[j] -= h;
                    let fd = (f.eval(x, y, &a) - f.eval(x, y, &b)) / (2.0 * h);
                    assert!((fd - g[j]).abs() < 1e-7 * (1.0 + fd.abs()), "{} p{j}", f.id);
                }
            }
        }
    }
}
