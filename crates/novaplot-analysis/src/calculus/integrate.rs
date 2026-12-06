//! Numerical integration (MTH-03).

use super::{CalculusError, check_len, finite_rows, scatter};
use crate::stats::NeumaierSum;

/// Quadrature rule of [`integrate`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntegrationMethod {
    /// Trapezoid rule (straight lines between the points), like `numpy.trapezoid`.
    #[default]
    Trapezoid,
    /// Composite Simpson rule on the irregular grid, like `scipy.integrate.simpson`.
    Simpson,
}

/// Result of [`integrate`].
#[derive(Clone, Debug, PartialEq)]
pub struct Integral {
    /// Cumulative integral from the first point, one value per input point; 0 at the first
    /// finite point and NaN where the point is missing.
    pub cumulative: Vec<f64>,
    /// Total (signed) area.
    pub area: f64,
    /// Area of `|y|` with the same rule.
    pub abs_area: f64,
    /// x of the (first) point with the largest `|y|` (the peak).
    pub peak_x: f64,
    /// y at [`peak_x`](Self::peak_x).
    pub peak_y: f64,
}

/// Integrates `y` over `x` in row order (x descending gives a negative area).
///
/// - [`IntegrationMethod::Trapezoid`]: `Σ (xᵢ₊₁ − xᵢ)(yᵢ + yᵢ₊₁)/2`.
/// - [`IntegrationMethod::Simpson`]: each pair of intervals is integrated exactly by the
///   parabola through its three points, which handles uneven spacing; with an odd number of
///   intervals the last one uses the parabola through the last three points (Cartwright's
///   correction, as in `scipy.integrate.simpson` since SciPy 1.11). At the middle point of a
///   pair the cumulative value is the integral of that pair's parabola up to it. Exact for
///   cubics on uniform pairs and for quadratics on any grid. With only two points, or where
///   a triple has coinciding x, it falls back to the trapezoid rule.
///
/// Missing points are skipped (see the [module docs](super)). Needs two finite points.
pub fn integrate(
    x: &[f64],
    y: &[f64],
    method: IntegrationMethod,
) -> Result<Integral, CalculusError> {
    check_len(x, y)?;
    let rows = finite_rows(x, y);
    if rows.len() < 2 {
        return Err(CalculusError::TooFewPoints {
            needed: 2,
            got: rows.len(),
        });
    }
    let xs: Vec<f64> = rows.iter().map(|&i| x[i]).collect();
    let ys: Vec<f64> = rows.iter().map(|&i| y[i]).collect();
    let abs: Vec<f64> = ys.iter().map(|v| v.abs()).collect();
    let cum = cumulative(&xs, &ys, method);
    let abs_area = *cumulative(&xs, &abs, method).last().expect("two points");
    // The first of equal peaks.
    let peak = (1..ys.len()).fold(0, |p, i| if abs[i] > abs[p] { i } else { p });
    Ok(Integral {
        area: *cum.last().expect("two points"),
        cumulative: scatter(x.len(), &rows, &cum),
        abs_area,
        peak_x: xs[peak],
        peak_y: ys[peak],
    })
}

/// Cumulative integral of finite, distinct-enough points.
fn cumulative(xs: &[f64], ys: &[f64], method: IntegrationMethod) -> Vec<f64> {
    let n = xs.len();
    let trap = |i: usize| 0.5 * (xs[i + 1] - xs[i]) * (ys[i] + ys[i + 1]);
    let mut c = vec![0.0; n];
    let mut sum = NeumaierSum::default();
    if method == IntegrationMethod::Trapezoid || n < 3 {
        for i in 0..n - 1 {
            sum.add(trap(i));
            c[i + 1] = sum.total();
        }
        return c;
    }
    let mut i = 0;
    while i + 2 < n {
        match parabola(xs, ys, i) {
            Some(p) => {
                c[i + 1] = sum.total() + p.integral(xs[i], xs[i + 1]);
                sum.add(p.integral(xs[i], xs[i + 2]));
            }
            None => {
                sum.add(trap(i));
                c[i + 1] = sum.total();
                sum.add(trap(i + 1));
            }
        }
        c[i + 2] = sum.total();
        i += 2;
    }
    if i + 1 < n {
        let part = parabola(xs, ys, n - 3)
            .map_or_else(|| trap(n - 2), |p| p.integral(xs[n - 2], xs[n - 1]));
        sum.add(part);
        c[n - 1] = sum.total();
    }
    c
}

/// The parabola through three points in Newton form
/// `y₀ + d₁ (x − x₀) + d₂ (x − x₀)(x − x₁)`.
struct Parabola {
    x0: f64,
    h: f64,
    y0: f64,
    d1: f64,
    d2: f64,
}

/// The parabola through points `i`, `i + 1`, `i + 2`; `None` if two of their x coincide.
fn parabola(xs: &[f64], ys: &[f64], i: usize) -> Option<Parabola> {
    let (x0, x1, x2) = (xs[i], xs[i + 1], xs[i + 2]);
    if x0 == x1 || x1 == x2 || x0 == x2 {
        return None;
    }
    let d1 = (ys[i + 1] - ys[i]) / (x1 - x0);
    let d2 = ((ys[i + 2] - ys[i + 1]) / (x2 - x1) - d1) / (x2 - x0);
    Some(Parabola {
        x0,
        h: x1 - x0,
        y0: ys[i],
        d1,
        d2,
    })
}

impl Parabola {
    /// `∫ₐᵇ p(x) dx`.
    fn integral(&self, a: f64, b: f64) -> f64 {
        // With u = x − x₀: ∫ y₀ + d₁u + d₂u(u − h) du.
        let f = |x: f64| {
            let u = x - self.x0;
            u * (self.y0 + u * (self.d1 / 2.0 + self.d2 * (u / 3.0 - self.h / 2.0)))
        };
        f(b) - f(a)
    }
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    use IntegrationMethod::{Simpson, Trapezoid};

    #[test]
    fn trapezoid_matches_numpy() {
        // scipy.integrate.cumulative_trapezoid([0, 1, 4, 9], [0, 1, 2, 3], initial=0)
        // → [0, 0.5, 3, 9.5]; numpy.trapezoid gives 9.5.
        let r = integrate(&[0.0, 1.0, 2.0, 3.0], &[0.0, 1.0, 4.0, 9.0], Trapezoid).unwrap();
        assert_close(&r.cumulative, &[0.0, 0.5, 3.0, 9.5], 1e-15);
        assert_eq!(r.area, 9.5);
        assert_eq!(r.abs_area, 9.5);
        assert_eq!((r.peak_x, r.peak_y), (3.0, 9.0));
    }

    #[test]
    fn simpson_is_exact_for_x_squared_on_any_grid() {
        // ∫₀ˣ t² dt = x³/3, also for an even number of points and uneven spacing.
        for x in [
            vec![0.0, 1.0, 2.0, 3.0],
            vec![0.0, 0.5, 2.0, 3.0, 3.2],
            vec![-1.0, 0.1, 0.2, 1.7, 2.0, 2.5],
        ] {
            let y: Vec<f64> = x.iter().map(|v| v * v).collect();
            let r = integrate(&x, &y, Simpson).unwrap();
            let x0 = x[0];
            let want: Vec<f64> = x.iter().map(|v| (v.powi(3) - x0.powi(3)) / 3.0).collect();
            assert_close(&r.cumulative, &want, 1e-13);
        }
    }

    #[test]
    fn simpson_matches_scipy() {
        // scipy.integrate.simpson(x**3, x=[0, 1, 2, 3, 4]) → 64.0 (exact for cubics)
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y: Vec<f64> = x.iter().map(|v: &f64| v.powi(3)).collect();
        assert!((integrate(&x, &y, Simpson).unwrap().area - 64.0).abs() < 1e-12);
        // scipy.integrate.simpson([1, 3, 2, 5], x=[0, 1, 2, 3]) → 8.1666… (SciPy ≥ 1.11,
        // Cartwright end correction: (1 + 4·3 + 2)/3 + (−3/12 + 2·2/3 + 5·5/12) = 49/6).
        let r = integrate(&[0.0, 1.0, 2.0, 3.0], &[1.0, 3.0, 2.0, 5.0], Simpson).unwrap();
        assert!((r.area - 49.0 / 6.0).abs() < 1e-12, "{}", r.area);
    }

    #[test]
    fn integral_of_sine() {
        let n = 101;
        let x: Vec<f64> = (0..n)
            .map(|i| i as f64 * std::f64::consts::PI / (n - 1) as f64)
            .collect();
        let y: Vec<f64> = x.iter().map(|v| v.sin()).collect();
        let s = integrate(&x, &y, Simpson).unwrap();
        // Simpson error π·h⁴/180 ≈ 1.1·10⁻⁸ with h = π/100.
        assert!((s.area - 2.0).abs() < 2e-8, "{}", s.area);
        let t = integrate(&x, &y, Trapezoid).unwrap();
        assert!((t.area - 2.0).abs() < 2e-4, "{}", t.area);
        assert!((s.peak_x - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        // Cumulative ∫₀ˣ sin = 1 − cos x.
        for (c, v) in s.cumulative.iter().zip(&x) {
            assert!((c - (1.0 - v.cos())).abs() < 1e-6);
        }
    }

    #[test]
    fn absolute_area_and_missing_points() {
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y = [0.0, -2.0, f64::NAN, -2.0, 0.0];
        let r = integrate(&x, &y, Trapezoid).unwrap();
        // Points (0, 0), (1, −2), (3, −2), (4, 0): −1 − 4 − 1.
        assert_close(&r.cumulative, &[0.0, -1.0, f64::NAN, -5.0, -6.0], 1e-15);
        assert_eq!(r.abs_area, 6.0);
        assert_eq!((r.peak_x, r.peak_y), (1.0, -2.0));
        assert!(integrate(&[0.0, f64::NAN], &[1.0, 2.0], Simpson).is_err());
    }
}
