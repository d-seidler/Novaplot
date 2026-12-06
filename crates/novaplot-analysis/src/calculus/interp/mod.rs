//! 1-D interpolation library (MTH-01, WP-313): linear, cubic splines with four end
//! conditions, Akima and modified Akima, PCHIP, smoothing B-splines, the interpolating
//! polynomial and the step interpolants, with a choice of extrapolation.
//!
//! [`Interpolant`] is built once from the data and evaluated many times; [`interp1d`] does
//! both in one call. The data are prepared like for [`interpolate`](super::interpolate):
//! missing points dropped, the rest sorted by x, points with equal x merged into their mean y.

mod bspline;
mod cubic;

pub use bspline::BSpline;

use super::{CalculusError, check_len};

/// End conditions of a cubic spline ([`Interp1dMethod::CubicSpline`]), named like the
/// `bc_type` of `scipy.interpolate.CubicSpline`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SplineBoundary {
    /// Second derivative 0 at both ends.
    Natural,
    /// The third derivative is continuous at the second and the second-to-last point (SciPy's
    /// default). With three points the spline is the parabola through them.
    #[default]
    NotAKnot,
    /// Given first derivatives at the first and the last point.
    Clamped {
        /// Slope at the first point.
        start: f64,
        /// Slope at the last point.
        end: f64,
    },
    /// Value, first and second derivative agree at both ends; the first and last y must be
    /// equal. With [`Extrapolation::Method`] the curve repeats with the period of the x range.
    Periodic,
}

/// Interpolant of [`Interpolant`] and [`interp1d`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Interp1dMethod {
    /// Straight lines between neighbouring points (needs 2 points).
    #[default]
    Linear,
    /// Cubic spline with the given end conditions, like `scipy.interpolate.CubicSpline`
    /// (needs 2 points; with two it is the straight line, or the cubic with the clamped
    /// slopes).
    CubicSpline(SplineBoundary),
    /// Akima's piecewise cubic, like `scipy.interpolate.Akima1DInterpolator`: slopes from
    /// weighted neighbouring secants, so outliers do not ring through the whole curve.
    Akima,
    /// Modified Akima (`makima`, as in MATLAB and `Akima1DInterpolator(method="makima")`):
    /// avoids overshoot where the data are flat on one side.
    Makima,
    /// Monotone piecewise cubic Hermite interpolation (Fritsch–Carlson), like
    /// `scipy.interpolate.PchipInterpolator`: monotone where the data are, no overshoot.
    Pchip,
    /// B-spline of the given degree k (1 to 5) like `scipy.interpolate.splrep`: with
    /// `smoothing` s = 0 it interpolates, with s > 0 it smooths until the sum of squared
    /// residuals is s (see [`BSpline::fit`]). Needs k + 1 points.
    BSpline {
        /// Degree k (3 = cubic).
        degree: usize,
        /// Smoothing factor s ≥ 0, the target sum of squared residuals.
        smoothing: f64,
    },
    /// The polynomial of degree n − 1 through all n points (Lagrange, evaluated in Newton
    /// form). Meant for a handful of points: it oscillates wildly for many.
    Polynomial,
    /// Value of the nearest point; halfway between two points the left one wins (like
    /// `scipy.interpolate.interp1d(kind="nearest")`).
    Nearest,
    /// Value of the last point at or left of x (`interp1d(kind="previous")`).
    Previous,
    /// Value of the first point at or right of x (`interp1d(kind="next")`).
    Next,
}

/// What an [`Interpolant`] returns outside the x range of its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Extrapolation {
    /// NaN.
    #[default]
    None,
    /// The interpolant's value at the nearer end.
    Constant,
    /// The tangent at the nearer end (for the step methods, which have no slope, the line
    /// through the two end points).
    Linear,
    /// The method's own formula continued (the end piece of a piecewise curve, the whole
    /// polynomial, the periodic repetition of a periodic spline, the end value for steps).
    Method,
}

/// Internal representation of an interpolant.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Linear,
    /// Piecewise cubic Hermite with these slopes at the knots.
    Hermite(Vec<f64>),
    /// Newton divided-difference coefficients.
    Newton(Vec<f64>),
    BSpline(BSpline),
    Nearest,
    Previous,
    Next,
}

/// A 1-D interpolant built from data, evaluated with [`eval`](Self::eval).
#[derive(Clone, Debug, PartialEq)]
pub struct Interpolant {
    xs: Vec<f64>,
    ys: Vec<f64>,
    kind: Kind,
    periodic: bool,
    /// Tangent slopes at the first and last x (for [`Extrapolation::Linear`]).
    end_slopes: (f64, f64),
}

impl Interpolant {
    /// Builds the interpolant of `method` through `(x, y)`.
    ///
    /// Missing points are dropped, the rest sorted by x, equal x merged into their mean y.
    /// Fails if x and y differ in length, if too few points remain (one for nearest,
    /// previous, next and the polynomial, k + 1 for a B-spline, two otherwise), if a
    /// parameter is out of range, or if a periodic spline gets different first and last y.
    pub fn new(x: &[f64], y: &[f64], method: Interp1dMethod) -> Result<Self, CalculusError> {
        check_len(x, y)?;
        let (xs, ys) = prepare(x, y);
        Self::from_sorted(xs, ys, method)
    }

    /// Builds from prepared data (finite, strictly increasing x).
    fn from_sorted(
        xs: Vec<f64>,
        ys: Vec<f64>,
        method: Interp1dMethod,
    ) -> Result<Self, CalculusError> {
        use Interp1dMethod as M;
        let n = xs.len();
        let needed = match method {
            M::Nearest | M::Previous | M::Next | M::Polynomial => 1,
            M::BSpline { degree, smoothing } => {
                bspline::check_params(degree, smoothing)?;
                degree + 1
            }
            _ => 2,
        };
        if n < needed {
            return Err(CalculusError::TooFewPoints { needed, got: n });
        }
        let kind = match method {
            M::Linear => Kind::Linear,
            M::CubicSpline(bc) => Kind::Hermite(cubic::spline_slopes(&xs, &ys, bc)?),
            M::Akima => Kind::Hermite(cubic::akima_slopes(&xs, &ys, false)),
            M::Makima => Kind::Hermite(cubic::akima_slopes(&xs, &ys, true)),
            M::Pchip => Kind::Hermite(cubic::pchip_slopes(&xs, &ys)),
            M::BSpline { degree, smoothing } => {
                Kind::BSpline(BSpline::fit(&xs, &ys, degree, smoothing)?)
            }
            M::Polynomial => Kind::Newton(divided_differences(&xs, &ys)),
            M::Nearest => Kind::Nearest,
            M::Previous => Kind::Previous,
            M::Next => Kind::Next,
        };
        let mut out = Interpolant {
            xs,
            ys,
            kind,
            periodic: method == M::CubicSpline(SplineBoundary::Periodic),
            end_slopes: (0.0, 0.0),
        };
        out.end_slopes = match out.kind {
            // Steps have no slope: the secants of the end segments.
            Kind::Nearest | Kind::Previous | Kind::Next if n >= 2 => {
                let (x, y) = (&out.xs, &out.ys);
                (
                    (y[1] - y[0]) / (x[1] - x[0]),
                    (y[n - 1] - y[n - 2]) / (x[n - 1] - x[n - 2]),
                )
            }
            Kind::Nearest | Kind::Previous | Kind::Next => (0.0, 0.0),
            _ => (out.raw(out.xs[0], 1), out.raw(out.xs[n - 1], 1)),
        };
        Ok(out)
    }

    /// The prepared x values (sorted, distinct, finite).
    pub fn x(&self) -> &[f64] {
        &self.xs
    }

    /// The prepared y values belonging to [`x`](Self::x).
    pub fn y(&self) -> &[f64] {
        &self.ys
    }

    /// Value at `t`; outside the data's x range as `extrapolation` says. NaN for NaN.
    pub fn eval(&self, t: f64, extrapolation: Extrapolation) -> f64 {
        if t.is_nan() {
            return f64::NAN;
        }
        let n = self.xs.len();
        let (lo, hi) = (self.xs[0], self.xs[n - 1]);
        if (lo..=hi).contains(&t) {
            return self.raw(t, 0);
        }
        let (end, slope) = if t < lo {
            (lo, self.end_slopes.0)
        } else {
            (hi, self.end_slopes.1)
        };
        match extrapolation {
            Extrapolation::None => f64::NAN,
            Extrapolation::Constant => self.raw(end, 0),
            Extrapolation::Linear => self.raw(end, 0) + slope * (t - end),
            Extrapolation::Method => self.raw(self.wrap(t), 0),
        }
    }

    /// Values at each of `ts` (see [`eval`](Self::eval)).
    pub fn eval_many(&self, ts: &[f64], extrapolation: Extrapolation) -> Vec<f64> {
        ts.iter().map(|&t| self.eval(t, extrapolation)).collect()
    }

    /// The `order`-th derivative at `t` (order 0 is the value). Outside the data range the
    /// method's own formula is used (as with [`Extrapolation::Method`]); the step methods
    /// have derivative 0. NaN for NaN.
    pub fn derivative(&self, t: f64, order: usize) -> f64 {
        if t.is_nan() {
            return f64::NAN;
        }
        self.raw(self.wrap(t), order)
    }

    /// `t` moved into the period for a periodic spline.
    fn wrap(&self, t: f64) -> f64 {
        let n = self.xs.len();
        let (lo, hi) = (self.xs[0], self.xs[n - 1]);
        if self.periodic && !(lo..=hi).contains(&t) {
            lo + (t - lo).rem_euclid(hi - lo)
        } else {
            t
        }
    }

    /// The method's formula (and its derivatives) at `t`, without range checks.
    fn raw(&self, t: f64, order: usize) -> f64 {
        let (xs, ys) = (&self.xs, &self.ys);
        let n = xs.len();
        // Segment [xs[i], xs[i + 1]] containing t (the end segments beyond the range).
        let seg = || xs.partition_point(|&v| v <= t).clamp(1, n - 1) - 1;
        match &self.kind {
            Kind::Nearest | Kind::Previous | Kind::Next if order > 0 => 0.0,
            Kind::Nearest => {
                if n == 1 {
                    return ys[0];
                }
                let i = seg();
                if t - xs[i] <= xs[i + 1] - t {
                    ys[i]
                } else {
                    ys[i + 1]
                }
            }
            Kind::Previous => {
                let p = xs.partition_point(|&v| v <= t);
                ys[p.max(1) - 1]
            }
            Kind::Next => {
                let p = xs.partition_point(|&v| v < t);
                ys[p.min(n - 1)]
            }
            Kind::Linear => {
                let i = seg();
                let (x0, x1, y0, y1) = (xs[i], xs[i + 1], ys[i], ys[i + 1]);
                let h = x1 - x0;
                match order {
                    0 if (y1 - y0).is_finite() => y0 + (y1 - y0) * (t - x0) / h,
                    // y1 − y0 overflows (values near ±f64::MAX): weights instead of the step.
                    0 => {
                        let s = (t - x0) / h;
                        y0 * (1.0 - s) + y1 * s
                    }
                    1 => (y1 - y0) / h,
                    _ => 0.0,
                }
            }
            Kind::Hermite(d) => {
                let i = seg();
                cubic::hermite(
                    [xs[i], xs[i + 1]],
                    [ys[i], ys[i + 1]],
                    [d[i], d[i + 1]],
                    t,
                    order,
                )
            }
            Kind::Newton(c) => newton(xs, c, t, order),
            Kind::BSpline(b) => b.derivative_at(t, order),
        }
    }
}

/// Values of the `method` interpolant through `(x, y)` at each of `new_x`, with
/// `extrapolation` outside the data range (see [`Interpolant::new`] for the data handling
/// and errors).
pub fn interp1d(
    x: &[f64],
    y: &[f64],
    new_x: &[f64],
    method: Interp1dMethod,
    extrapolation: Extrapolation,
) -> Result<Vec<f64>, CalculusError> {
    Ok(Interpolant::new(x, y, method)?.eval_many(new_x, extrapolation))
}

/// Finite points sorted by x, with equal x merged into their mean y.
fn prepare(x: &[f64], y: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut xs, mut ys): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < pts.len() {
        let j = i + pts[i..].iter().take_while(|p| p.0 == pts[i].0).count();
        xs.push(pts[i].0);
        let k = (j - i) as f64;
        let mean = pts[i..j].iter().map(|p| p.1).sum::<f64>() / k;
        // The sum overflows for values near ±f64::MAX; the mean of y/k does not.
        ys.push(if mean.is_finite() {
            mean
        } else {
            pts[i..j].iter().map(|p| p.1 / k).sum()
        });
        i = j;
    }
    (xs, ys)
}

/// Newton divided differences `f[x₀], f[x₀,x₁], …` of the points.
fn divided_differences(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    let n = xs.len();
    let mut c = ys.to_vec();
    for j in 1..n {
        for i in (j..n).rev() {
            c[i] = (c[i] - c[i - 1]) / (xs[i] - xs[i - j]);
        }
    }
    c
}

/// `order`-th derivative of the Newton polynomial at `t` by Horner's scheme carrying the
/// Taylor coefficients `p⁽ʲ⁾(t)/j!`.
fn newton(xs: &[f64], c: &[f64], t: f64, order: usize) -> f64 {
    if order >= c.len() {
        return 0.0;
    }
    let mut acc = vec![0.0; order + 1];
    for k in (0..c.len()).rev() {
        let w = t - xs[k];
        for j in (1..=order).rev() {
            acc[j] = acc[j] * w + acc[j - 1];
        }
        acc[0] = acc[0] * w + c[k];
    }
    acc[order] * (1..=order).map(|v| v as f64).product::<f64>()
}
