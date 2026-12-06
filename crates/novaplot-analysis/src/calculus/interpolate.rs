//! Interpolation onto new x values (MTH-01); the full method family is in
//! [`interp1d`](super::interp1d).

use super::CalculusError;
use super::interp::{Extrapolation, Interp1dMethod, SplineBoundary, interp1d};

/// Interpolant of [`interpolate`] (the three classic methods; [`Interp1dMethod`] has all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InterpolationMethod {
    /// Straight lines between neighbouring points.
    #[default]
    Linear,
    /// Natural cubic spline (second derivative 0 at both ends), like
    /// `scipy.interpolate.CubicSpline(x, y, bc_type="natural")`.
    CubicSpline,
    /// Value of the nearest point; halfway between two points the left one wins (like
    /// `scipy.interpolate.interp1d(kind="nearest")`).
    Nearest,
}

impl From<InterpolationMethod> for Interp1dMethod {
    fn from(m: InterpolationMethod) -> Self {
        match m {
            InterpolationMethod::Linear => Interp1dMethod::Linear,
            InterpolationMethod::CubicSpline => {
                Interp1dMethod::CubicSpline(SplineBoundary::Natural)
            }
            InterpolationMethod::Nearest => Interp1dMethod::Nearest,
        }
    }
}

/// Values of the curve through `(x, y)` at each of `new_x`.
///
/// The data are prepared first: points with a missing x or y are dropped, the rest sorted by
/// x, and points with equal x replaced by one point with their mean y. Outside the data
/// range the result is NaN, unless `extrapolate` is set: then linear and spline extend
/// their end piece and nearest repeats the end value. A NaN in `new_x` gives NaN.
///
/// Needs one point for nearest and two for linear; the spline needs three (with two it is
/// the straight line).
pub fn interpolate(
    x: &[f64],
    y: &[f64],
    new_x: &[f64],
    method: InterpolationMethod,
    extrapolate: bool,
) -> Result<Vec<f64>, CalculusError> {
    let extrapolation = if extrapolate {
        Extrapolation::Method
    } else {
        Extrapolation::None
    };
    interp1d(x, y, new_x, method.into(), extrapolation)
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    use InterpolationMethod::{CubicSpline, Linear, Nearest};

    const NAN: f64 = f64::NAN;

    #[test]
    fn linear_and_nearest() {
        let x = [0.0, 1.0, 3.0];
        let y = [0.0, 10.0, 30.0];
        let at = [-1.0, 0.0, 0.5, 2.0, 3.0, 4.0, NAN];
        assert_close(
            &interpolate(&x, &y, &at, Linear, false).unwrap(),
            &[NAN, 0.0, 5.0, 20.0, 30.0, NAN, NAN],
            1e-15,
        );
        assert_close(
            &interpolate(&x, &y, &at, Linear, true).unwrap(),
            &[-10.0, 0.0, 5.0, 20.0, 30.0, 40.0, NAN],
            1e-15,
        );
        // Ties like interp1d(kind="nearest"): the left point wins at 0.5 and 2.
        assert_close(
            &interpolate(&x, &y, &at, Nearest, true).unwrap(),
            &[0.0, 0.0, 0.0, 10.0, 30.0, 30.0, NAN],
            1e-15,
        );
    }

    // The natural spline against SciPy is `natural_spline_matches_hand_solved_system` in
    // tests/interpolation.rs (same code path through `interp1d`).
    #[test]
    fn natural_spline_reproduces_lines() {
        // Reproduces straight lines on irregular grids, and the knots themselves.
        let x = [0.0, 0.3, 1.0, 2.5, 2.7, 4.0];
        let y: Vec<f64> = x.iter().map(|v| 2.0 * v - 1.0).collect();
        let at = [0.1, 1.7, 3.9, 2.5];
        let want: Vec<f64> = at.iter().map(|v| 2.0 * v - 1.0).collect();
        assert_close(
            &interpolate(&x, &y, &at, CubicSpline, false).unwrap(),
            &want,
            1e-13,
        );
    }

    #[test]
    fn spline_of_sine_is_accurate() {
        let x: Vec<f64> = (0..=40).map(|i| i as f64 * 0.25).collect();
        let y: Vec<f64> = x.iter().map(|v| v.sin()).collect();
        let at: Vec<f64> = (1..100).map(|i| 1.0 + i as f64 * 0.08).collect();
        let s = interpolate(&x, &y, &at, CubicSpline, false).unwrap();
        for (t, v) in at.iter().zip(&s) {
            assert!((v - t.sin()).abs() < 5e-4, "{t}: {v}");
        }
    }

    #[test]
    fn values_near_f64_max_do_not_overflow() {
        let big = f64::MAX;
        // y1 − y0 = ∞: the knots and the midpoint stay finite (were NaN and ∞).
        assert_eq!(
            interpolate(&[0.0, 1.0], &[-big, big], &[0.0, 0.5, 1.0], Linear, false).unwrap(),
            vec![-big, 0.0, big]
        );
        // The mean of duplicate points near f64::MAX (was ∞).
        assert_eq!(
            interpolate(&[1.0, 1.0, 2.0], &[big, big, 0.0], &[1.0], Linear, false).unwrap(),
            vec![big]
        );
    }

    #[test]
    fn unsorted_duplicates_and_missing() {
        let x = [3.0, 1.0, NAN, 1.0, 0.0];
        let y = [30.0, 8.0, 99.0, 12.0, 0.0];
        // Sorted and merged: (0, 0), (1, 10), (3, 30).
        assert_close(
            &interpolate(&x, &y, &[1.0, 2.0], Linear, false).unwrap(),
            &[10.0, 20.0],
            1e-15,
        );
        assert_eq!(
            interpolate(&[1.0, 1.0], &[2.0, 4.0], &[1.0], Linear, false),
            Err(CalculusError::TooFewPoints { needed: 2, got: 1 })
        );
        assert_eq!(
            interpolate(&[1.0, 1.0], &[2.0, 4.0], &[1.0, 5.0], Nearest, true).unwrap(),
            vec![3.0, 3.0]
        );
    }
}
