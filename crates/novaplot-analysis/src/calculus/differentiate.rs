//! Numerical derivatives (MTH-02).

use super::{CalculusError, check_distinct, check_len, finite_rows, scatter};
use crate::smooth::savitzky_golay;

/// Relative tolerance on the x steps for "uniformly spaced".
const UNIFORM_TOL: f64 = 1e-6;

/// How [`differentiate`] estimates the derivative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DerivativeMethod {
    /// Three-point differences on the (possibly irregular) grid, like `numpy.gradient(y, x)`.
    CentralDifference,
    /// Derivative of a local least-squares polynomial (Savitzky–Golay); needs uniformly
    /// spaced x and smooths the noise at the same time.
    SavitzkyGolay {
        /// Window width in points (odd, greater than `order`).
        window: usize,
        /// Polynomial order (at least the derivative order).
        order: usize,
    },
}

/// The `order`-th derivative (1 or 2) of `y` with respect to `x`, one value per point.
///
/// - [`DerivativeMethod::CentralDifference`], first derivative: the second-order accurate
///   three-point formula for unequal spacing (`h₁ = xᵢ − xᵢ₋₁`, `h₂ = xᵢ₊₁ − xᵢ`)
///   `y′ᵢ = −h₂/(h₁(h₁+h₂)) yᵢ₋₁ + (h₂−h₁)/(h₁h₂) yᵢ + h₁/(h₂(h₁+h₂)) yᵢ₊₁`, and one-sided
///   differences at the ends; identical to `numpy.gradient(y, x)` (`edge_order = 1`).
///   Second derivative: the second derivative of the parabola through each three
///   neighbours; the end points take the value of their neighbour (the same parabola).
/// - [`DerivativeMethod::SavitzkyGolay`]: [`savitzky_golay`] with `deriv = order` and the
///   x step as spacing. Fails with [`CalculusError::NonUniformSpacing`] unless the finite x
///   values are uniformly spaced (relative tolerance 10⁻⁶).
///
/// Missing points are skipped (see the [module docs](super)); the output is NaN there.
/// Central differences need distinct consecutive x.
pub fn differentiate(
    x: &[f64],
    y: &[f64],
    method: DerivativeMethod,
    order: usize,
) -> Result<Vec<f64>, CalculusError> {
    check_len(x, y)?;
    if !(1..=2).contains(&order) {
        return Err(CalculusError::InvalidParameter(format!(
            "derivative order must be 1 or 2, got {order}"
        )));
    }
    match method {
        DerivativeMethod::CentralDifference => central(x, y, order),
        DerivativeMethod::SavitzkyGolay {
            window,
            order: poly,
        } => savgol(x, y, window, poly, order),
    }
}

fn central(x: &[f64], y: &[f64], order: usize) -> Result<Vec<f64>, CalculusError> {
    let rows = finite_rows(x, y);
    let xs: Vec<f64> = rows.iter().map(|&i| x[i]).collect();
    let ys: Vec<f64> = rows.iter().map(|&i| y[i]).collect();
    let n = xs.len();
    let needed = order + 1;
    if n < needed {
        return Err(CalculusError::TooFewPoints { needed, got: n });
    }
    check_distinct(&xs)?;
    let mut d = vec![0.0; n];
    if order == 1 {
        d[0] = (ys[1] - ys[0]) / (xs[1] - xs[0]);
        d[n - 1] = (ys[n - 1] - ys[n - 2]) / (xs[n - 1] - xs[n - 2]);
        for i in 1..n - 1 {
            let (h1, h2) = (xs[i] - xs[i - 1], xs[i + 1] - xs[i]);
            d[i] = -h2 / (h1 * (h1 + h2)) * ys[i - 1]
                + (h2 - h1) / (h1 * h2) * ys[i]
                + h1 / (h2 * (h1 + h2)) * ys[i + 1];
        }
    } else {
        for i in 1..n - 1 {
            let (h1, h2) = (xs[i] - xs[i - 1], xs[i + 1] - xs[i]);
            d[i] = 2.0
                * (ys[i - 1] / (h1 * (h1 + h2)) - ys[i] / (h1 * h2) + ys[i + 1] / (h2 * (h1 + h2)));
        }
        d[0] = d[1];
        d[n - 1] = d[n - 2];
    }
    Ok(scatter(x.len(), &rows, &d))
}

fn savgol(
    x: &[f64],
    y: &[f64],
    window: usize,
    poly: usize,
    order: usize,
) -> Result<Vec<f64>, CalculusError> {
    // Rows with a finite x; missing y inside them are handled by `savitzky_golay`.
    let rows: Vec<usize> = (0..x.len()).filter(|&i| x[i].is_finite()).collect();
    let xs: Vec<f64> = rows.iter().map(|&i| x[i]).collect();
    if xs.len() < 2 {
        return Err(CalculusError::TooFewPoints {
            needed: window.max(2),
            got: xs.len(),
        });
    }
    let delta = (xs[xs.len() - 1] - xs[0]) / (xs.len() - 1) as f64;
    if delta == 0.0
        || xs
            .windows(2)
            .any(|w| ((w[1] - w[0]) - delta).abs() > UNIFORM_TOL * delta.abs())
    {
        return Err(CalculusError::NonUniformSpacing);
    }
    let ys: Vec<f64> = rows.iter().map(|&i| y[i]).collect();
    let mut d = savitzky_golay(&ys, window, poly, order, delta.abs())?;
    if delta < 0.0 && order % 2 == 1 {
        d.iter_mut().for_each(|v| *v = -*v);
    }
    // NaN where y is missing (the filter would fill those gaps).
    for (v, yv) in d.iter_mut().zip(&ys) {
        if !yv.is_finite() {
            *v = f64::NAN;
        }
    }
    Ok(scatter(x.len(), &rows, &d))
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    const CD: DerivativeMethod = DerivativeMethod::CentralDifference;

    #[test]
    fn central_differences_match_numpy_gradient() {
        // numpy.gradient([1, 4, 9, 16, 25], [1, 2, 3, 4, 5]) → [3, 4, 6, 8, 9]
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let y = [1.0, 4.0, 9.0, 16.0, 25.0];
        assert_close(
            &differentiate(&x, &y, CD, 1).unwrap(),
            &[3.0, 4.0, 6.0, 8.0, 9.0],
            1e-14,
        );
        // numpy.gradient([0, 1, 9], [0, 1, 3]) → [1, 2, 4] (uneven spacing)
        assert_close(
            &differentiate(&[0.0, 1.0, 3.0], &[0.0, 1.0, 9.0], CD, 1).unwrap(),
            &[1.0, 2.0, 4.0],
            1e-14,
        );
        // numpy.gradient([2, 5, 3, 8], [0, 0.5, 2, 2.5]) → [6, 4.1666…, 7.1666…, 10]
        assert_close(
            &differentiate(&[0.0, 0.5, 2.0, 2.5], &[2.0, 5.0, 3.0, 8.0], CD, 1).unwrap(),
            &[6.0, 25.0 / 6.0, 43.0 / 6.0, 10.0],
            1e-14,
        );
    }

    #[test]
    fn derivative_of_sine_is_cosine() {
        let n = 201;
        let x: Vec<f64> = (0..n).map(|i| i as f64 * 0.01).collect();
        let y: Vec<f64> = x.iter().map(|v| v.sin()).collect();
        let d = differentiate(&x, &y, CD, 1).unwrap();
        // Interior error ≈ h²/6 · |cos|.
        for i in 1..n - 1 {
            assert!((d[i] - x[i].cos()).abs() < 2e-5, "{i}");
        }
        // Second difference: error ≈ h²/12 · |sin| ≤ 8.4·10⁻⁶.
        let d2 = differentiate(&x, &y, CD, 2).unwrap();
        for i in 1..n - 1 {
            assert!((d2[i] + x[i].sin()).abs() < 1e-5, "{i}");
        }
    }

    #[test]
    fn second_derivative_of_a_parabola_is_exact_on_irregular_grids() {
        let x = [-1.0, 0.0, 0.3, 1.5, 4.0];
        let y: Vec<f64> = x.iter().map(|v| 3.0 * v * v - v + 2.0).collect();
        assert_close(&differentiate(&x, &y, CD, 2).unwrap(), &[6.0; 5], 1e-12);
        let d = differentiate(&x, &y, CD, 1).unwrap();
        for i in 1..4 {
            assert!((d[i] - (6.0 * x[i] - 1.0)).abs() < 1e-12);
        }
    }

    #[test]
    fn missing_points_are_skipped() {
        let x = [0.0, 1.0, f64::NAN, 3.0, 4.0];
        let y = [0.0, 1.0, 5.0, f64::NAN, 16.0];
        // Remaining points (0, 0), (1, 1), (4, 16): numpy.gradient([0, 1, 16], [0, 1, 4])
        // → [1, 2, 5].
        assert_close(
            &differentiate(&x, &y, CD, 1).unwrap(),
            &[1.0, 2.0, f64::NAN, f64::NAN, 5.0],
            1e-14,
        );
    }

    #[test]
    fn savitzky_golay_derivative() {
        // A quadratic fit reproduces the derivative of a parabola exactly, also at the ends;
        // x descending flips the sign of the step.
        let x: Vec<f64> = (0..9).map(|i| 1.0 + 0.5 * i as f64).collect();
        let y: Vec<f64> = x.iter().map(|v| v * v).collect();
        let sg = DerivativeMethod::SavitzkyGolay {
            window: 5,
            order: 2,
        };
        let want: Vec<f64> = x.iter().map(|v| 2.0 * v).collect();
        assert_close(&differentiate(&x, &y, sg, 1).unwrap(), &want, 1e-10);
        assert_close(&differentiate(&x, &y, sg, 2).unwrap(), &[2.0; 9], 1e-10);
        let (xr, yr): (Vec<f64>, Vec<f64>) = x.iter().rev().zip(y.iter().rev()).unzip();
        let wr: Vec<f64> = want.iter().rev().copied().collect();
        assert_close(&differentiate(&xr, &yr, sg, 1).unwrap(), &wr, 1e-10);

        let mut uneven = x.clone();
        uneven[3] += 0.1;
        assert_eq!(
            differentiate(&uneven, &y, sg, 1),
            Err(CalculusError::NonUniformSpacing)
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(
            differentiate(&[0.0], &[1.0, 2.0], CD, 1),
            Err(CalculusError::LengthMismatch { .. })
        ));
        assert!(differentiate(&[0.0, 1.0], &[1.0, 2.0], CD, 3).is_err());
        assert_eq!(
            differentiate(&[0.0, 1.0], &[1.0, 2.0], CD, 2),
            Err(CalculusError::TooFewPoints { needed: 3, got: 2 })
        );
        assert_eq!(
            differentiate(&[0.0, 1.0, 1.0], &[1.0, 2.0, 3.0], CD, 1),
            Err(CalculusError::DuplicateX(1.0))
        );
    }
}
