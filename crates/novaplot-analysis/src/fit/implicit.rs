//! Implicit fits `F(x, y; p) = 0` by orthogonal distance regression (WP-303): circles,
//! ellipses and any implicit curve.
//!
//! [`implicit_fit`] minimises the sum of squared weighted geometric distances
//!
//! ```text
//! S(p) = Σᵢ min { δ²/σxᵢ² + ε²/σyᵢ²  :  F(xᵢ + δ, yᵢ + ε; p) = 0 }
//! ```
//!
//! by variable projection: for given `p` the foot point of every data point on the curve is
//! found by a Gauss–Newton iteration in σ-scaled coordinates, and the signed distance
//! `dᵢ(p)` is the residual of an ordinary [`fit`]. Its Jacobian is exact at the foot point,
//! `∂dᵢ/∂p = F_p / ‖(σx F_x, σy F_y)‖` (the foot point is stationary, so its own dependence on
//! `p` drops out). The result is the ODR solution of the implicit problem (ODRPACK's
//! implicit mode solves the same problem with a penalty method).
//!
//! The fit conventions (bounds, fixed parameters, rank handling) are those of [`fit`].
//! With σx or σy given and [`ErrorScaling::Auto`] the covariance is not scaled (absolute
//! errors); otherwise it is scaled by `S / dof`. R² is not defined for implicit models and
//! reported as NaN.

use super::odr::OdrData;
use super::{ErrorScaling, FitError, FitOptions, FitResult, Model, ParamSpec, Weights, fit};

/// An implicit model `F(x, y; p) = 0`.
pub trait ImplicitModel {
    /// Number of parameters.
    fn n_params(&self) -> usize;
    /// The value `F(x, y; p)` (zero on the curve).
    fn value(&self, x: f64, y: f64, p: &[f64]) -> f64;
    /// `∂F/∂p` written to `out`; return false if not available (central differences).
    fn gradient(&self, x: f64, y: f64, p: &[f64], out: &mut [f64]) -> bool {
        let _ = (x, y, p, out);
        false
    }
    /// `(∂F/∂x, ∂F/∂y)`, or `None` for central differences.
    fn gradient_xy(&self, x: f64, y: f64, p: &[f64]) -> Option<(f64, f64)> {
        let _ = (x, y, p);
        None
    }
}

/// Circle with centre (xc, yc) and radius r: `F = √((x−xc)² + (y−yc)²) − r`.
/// Parameters `[xc, yc, r]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Circle;

impl ImplicitModel for Circle {
    fn n_params(&self) -> usize {
        3
    }

    fn value(&self, x: f64, y: f64, p: &[f64]) -> f64 {
        (x - p[0]).hypot(y - p[1]) - p[2]
    }

    fn gradient(&self, x: f64, y: f64, p: &[f64], out: &mut [f64]) -> bool {
        let (fx, fy) = self.gradient_xy(x, y, p).unwrap_or((0.0, 0.0));
        out[0] = -fx;
        out[1] = -fy;
        out[2] = -1.0;
        true
    }

    fn gradient_xy(&self, x: f64, y: f64, p: &[f64]) -> Option<(f64, f64)> {
        let (u, v) = (x - p[0], y - p[1]);
        let r = u.hypot(v);
        Some(if r > 0.0 { (u / r, v / r) } else { (1.0, 0.0) })
    }
}

/// Ellipse with centre (xc, yc), semi-axes a, b and rotation θ (radians, of the a axis
/// against the x axis): `F = u²/a² + v²/b² − 1` with `u = (x−xc) cos θ + (y−yc) sin θ`,
/// `v = −(x−xc) sin θ + (y−yc) cos θ`. Parameters `[xc, yc, a, b, θ]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ellipse;

impl Ellipse {
    fn uv(x: f64, y: f64, p: &[f64]) -> (f64, f64, f64, f64) {
        let (s, c) = p[4].sin_cos();
        let (dx, dy) = (x - p[0], y - p[1]);
        (dx * c + dy * s, -dx * s + dy * c, s, c)
    }
}

impl ImplicitModel for Ellipse {
    fn n_params(&self) -> usize {
        5
    }

    fn value(&self, x: f64, y: f64, p: &[f64]) -> f64 {
        let (u, v, _, _) = Self::uv(x, y, p);
        (u / p[2]).powi(2) + (v / p[3]).powi(2) - 1.0
    }

    fn gradient(&self, x: f64, y: f64, p: &[f64], out: &mut [f64]) -> bool {
        let (u, v, s, c) = Self::uv(x, y, p);
        let (a, b) = (p[2], p[3]);
        let (fu, fv) = (2.0 * u / (a * a), 2.0 * v / (b * b));
        out[0] = -(fu * c - fv * s);
        out[1] = -(fu * s + fv * c);
        out[2] = -2.0 * u * u / (a * a * a);
        out[3] = -2.0 * v * v / (b * b * b);
        out[4] = fu * v - fv * u;
        true
    }

    fn gradient_xy(&self, x: f64, y: f64, p: &[f64]) -> Option<(f64, f64)> {
        let (u, v, s, c) = Self::uv(x, y, p);
        let (fu, fv) = (2.0 * u / (p[2] * p[2]), 2.0 * v / (p[3] * p[3]));
        Some((fu * c - fv * s, fu * s + fv * c))
    }
}

/// A closure `F(x, y, p)` as an [`ImplicitModel`] (derivatives by central differences).
pub struct ImplicitFn<F> {
    n_params: usize,
    f: F,
}

impl<F: Fn(f64, f64, &[f64]) -> f64> ImplicitFn<F> {
    /// The implicit model `f(x, y, p) = 0` with `n_params` parameters.
    pub fn new(n_params: usize, f: F) -> Self {
        Self { n_params, f }
    }
}

impl<F: Fn(f64, f64, &[f64]) -> f64> ImplicitModel for ImplicitFn<F> {
    fn n_params(&self) -> usize {
        self.n_params
    }

    fn value(&self, x: f64, y: f64, p: &[f64]) -> f64 {
        (self.f)(x, y, p)
    }
}

/// Result of [`implicit_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct ImplicitResult {
    /// The fit of the signed distances: parameters, errors, covariance, χ² = S, … Its
    /// `residuals` are the negated signed distances.
    pub fit: FitResult,
    /// Signed weighted distance of every point from the curve (positive where F > 0; NaN for
    /// skipped points).
    pub distances: Vec<f64>,
    /// x of the foot points on the fitted curve.
    pub x_fit: Vec<f64>,
    /// y of the foot points on the fitted curve.
    pub y_fit: Vec<f64>,
}

/// Fits the implicit model to the points by orthogonal distance regression. Missing σ are 1;
/// σx = 0 (or σy = 0) restricts the correction of that point to y (or x).
pub fn implicit_fit(
    model: &dyn ImplicitModel,
    data: &OdrData,
    params: &[ParamSpec],
    opts: &FitOptions,
) -> Result<ImplicitResult, FitError> {
    let sig = data.sigmas(true)?;
    let n = data.x.len();
    let target: Vec<f64> = sig
        .iter()
        .map(|s| if s.is_some() { 0.0 } else { f64::NAN })
        .collect();
    let problem = Projection {
        model,
        x: data.x,
        y: data.y,
        sig: &sig,
    };
    let mut opts = opts.clone();
    if opts.error_scaling == ErrorScaling::Auto && data.has_sigma() {
        opts.error_scaling = ErrorScaling::Never;
    }
    let mut result = fit(&problem, &target, &Weights::None, params, &opts)?;
    result.r_squared = f64::NAN;
    result.adj_r_squared = f64::NAN;

    let mut distances = vec![f64::NAN; n];
    let mut x_fit = vec![f64::NAN; n];
    let mut y_fit = vec![f64::NAN; n];
    for i in 0..n {
        if let Some((sx, sy)) = sig[i] {
            let foot = problem.foot(i, sx, sy, &result.params);
            distances[i] = foot.distance;
            x_fit[i] = data.x[i] + sx * foot.u;
            y_fit[i] = data.y[i] + sy * foot.v;
        }
    }
    Ok(ImplicitResult {
        fit: result,
        distances,
        x_fit,
        y_fit,
    })
}

/// Start values `[xc, yc, r]` for a circle by the algebraic (Kåsa) fit
/// `x² + y² = A + B x + C y`, or `None` with fewer than 3 non-collinear points.
pub fn circle_guess(x: &[f64], y: &[f64]) -> Option<[f64; 3]> {
    use crate::regression::{Design, RegressionOptions, regress};
    let z: Vec<f64> = x.iter().zip(y).map(|(x, y)| x * x + y * y).collect();
    let reg = regress(
        &Design::multiple(&[x, y], true),
        &z,
        &RegressionOptions::default(),
    )
    .ok()?;
    let (xc, yc) = (reg.coefficients[1] / 2.0, reg.coefficients[2] / 2.0);
    let r2 = reg.coefficients[0] + xc * xc + yc * yc;
    (r2 > 0.0).then(|| [xc, yc, r2.sqrt()])
}

/// The foot point of one data point, in σ-scaled coordinates.
struct Foot {
    u: f64,
    v: f64,
    distance: f64,
    /// `‖(σx F_x, σy F_y)‖` at the foot point.
    grad_norm: f64,
    /// Foot point in data coordinates.
    x: f64,
    y: f64,
}

/// The implicit problem as an explicit model of signed distances (target 0).
struct Projection<'a> {
    model: &'a dyn ImplicitModel,
    x: &'a [f64],
    y: &'a [f64],
    sig: &'a [Option<(f64, f64)>],
}

impl Projection<'_> {
    fn grad_xy(&self, x: f64, y: f64, p: &[f64]) -> (f64, f64) {
        if let Some(g) = self.model.gradient_xy(x, y, p) {
            return g;
        }
        let h = |v: f64| f64::EPSILON.cbrt() * v.abs().max(1.0);
        let (hx, hy) = (h(x), h(y));
        let fx = (self.model.value(x + hx, y, p) - self.model.value(x - hx, y, p)) / (2.0 * hx);
        let fy = (self.model.value(x, y + hy, p) - self.model.value(x, y - hy, p)) / (2.0 * hy);
        (fx, fy)
    }

    /// Closest point of the curve to point `i` in the metric `δ²/σx² + ε²/σy²`: iterate
    /// `z ← ((∇G·z − G)/‖∇G‖²) ∇G` for `G(u, v) = F(x + σx u, y + σy v)`, halving steps that
    /// increase |G|.
    fn foot(&self, i: usize, sx: f64, sy: f64, p: &[f64]) -> Foot {
        let (x0, y0) = (self.x[i], self.y[i]);
        let at = |u: f64, v: f64| (x0 + sx * u, y0 + sy * v);
        let g_at = |u: f64, v: f64| {
            let (x, y) = at(u, v);
            let (fx, fy) = self.grad_xy(x, y, p);
            (self.model.value(x, y, p), sx * fx, sy * fy)
        };
        let (mut u, mut v) = (0.0, 0.0);
        let (mut g, mut gu, mut gv) = g_at(u, v);
        for _ in 0..100 {
            let n2 = gu * gu + gv * gv;
            if n2.is_nan() || n2 <= 0.0 || !n2.is_finite() {
                break;
            }
            let t = (gu * u + gv * v - g) / n2;
            let (mut un, mut vn) = (t * gu, t * gv);
            let (mut gn, mut gun, mut gvn) = g_at(un, vn);
            let mut halvings = 0;
            while !(gn.abs() <= g.abs() || gn.abs() <= 1e-15) && halvings < 30 {
                un = 0.5 * (un + u);
                vn = 0.5 * (vn + v);
                (gn, gun, gvn) = g_at(un, vn);
                halvings += 1;
            }
            let step = (un - u).hypot(vn - v);
            (u, v, g, gu, gv) = (un, vn, gn, gun, gvn);
            if step <= 1e-15 * u.hypot(v).max(f64::MIN_POSITIVE) || g == 0.0 && step == 0.0 {
                break;
            }
        }
        let grad_norm = gu.hypot(gv);
        let distance = if grad_norm > 0.0 {
            -(gu * u + gv * v) / grad_norm
        } else {
            u.hypot(v)
        };
        let (x, y) = at(u, v);
        Foot {
            u,
            v,
            distance,
            grad_norm,
            x,
            y,
        }
    }
}

impl Model for Projection<'_> {
    fn n_params(&self) -> usize {
        self.model.n_params()
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = match self.sig[i] {
                Some((sx, sy)) => self.foot(i, sx, sy, p).distance,
                None => 0.0,
            };
        }
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.model.n_params();
        let mut q = p.to_vec();
        for (i, row) in jac.chunks_mut(np).enumerate() {
            let Some((sx, sy)) = self.sig[i] else {
                row.fill(0.0);
                continue;
            };
            let foot = self.foot(i, sx, sy, p);
            if !self.model.gradient(foot.x, foot.y, p, row) {
                for j in 0..np {
                    let h = f64::EPSILON.cbrt() * p[j].abs().max(f64::EPSILON.sqrt());
                    q[j] = p[j] + h;
                    let fp = self.model.value(foot.x, foot.y, &q);
                    q[j] = p[j] - h;
                    let fm = self.model.value(foot.x, foot.y, &q);
                    q[j] = p[j];
                    row[j] = (fp - fm) / (2.0 * h);
                }
            }
            let scale = if foot.grad_norm > 0.0 {
                1.0 / foot.grad_norm
            } else {
                0.0
            };
            for r in row.iter_mut() {
                *r *= scale;
            }
        }
        true
    }
}
