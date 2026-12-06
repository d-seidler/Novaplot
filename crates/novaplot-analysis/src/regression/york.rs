//! Straight lines with errors in both variables (WP-304): York regression with (correlated)
//! per-point X and Y errors and Deming regression with a constant error-variance ratio.
//!
//! - [`york`] follows York, Evensen, López Martínez & De Basabe Delgado (2004), "Unified
//!   equations for the slope, intercept, and standard errors of the best straight line",
//!   Am. J. Phys. 72, 367: the closed iteration of their section III for the slope, then
//!   intercept, standard errors and the goodness of fit `S / (n − 2)` (MSWD). The solution is
//!   the maximum-likelihood line, the same as orthogonal distance regression with the given σ
//!   (for uncorrelated errors). The standard errors are absolute (not scaled by the MSWD).
//! - [`deming`] is the closed-form errors-in-variables line for a known ratio
//!   `λ = σy² / σx²` of the error variances (Deming 1943); λ = 1 is orthogonal regression
//!   (the major axis). Its standard errors are jackknife estimates, as in R's `mcr` package.

use super::RegressionError;

/// A straight line `y = intercept + slope · x` with errors in both variables.
#[derive(Clone, Debug, PartialEq)]
pub struct LineFit {
    /// Slope b.
    pub slope: f64,
    /// Intercept a.
    pub intercept: f64,
    /// Standard error of the slope.
    pub slope_error: f64,
    /// Standard error of the intercept.
    pub intercept_error: f64,
    /// Covariance of intercept and slope.
    pub covariance: f64,
    /// York: weighted sum of squares S = Σ Wᵢ (yᵢ − b xᵢ − a)². Deming: residual sum of
    /// squares of the orthogonal-type distances `Σ (yᵢ − a − b xᵢ)² / (λ + b²)`.
    pub chi2: f64,
    /// `chi2 / (n − 2)` (York's MSWD; NaN for n = 2).
    pub reduced_chi2: f64,
    /// Points used.
    pub n_used: usize,
    /// Iterations of the slope (0 for the closed form).
    pub iterations: usize,
}

/// York regression of `y` on `x` with standard errors `sigma_x`, `sigma_y` and optional
/// correlation coefficients `r` of the X and Y errors per point.
///
/// Points with a non-finite value or a NaN σ are skipped; σ ≤ 0 or |r| > 1 is an error.
pub fn york(
    x: &[f64],
    y: &[f64],
    sigma_x: &[f64],
    sigma_y: &[f64],
    r: Option<&[f64]>,
) -> Result<LineFit, RegressionError> {
    let n = x.len();
    check(n, y.len(), "y")?;
    check(n, sigma_x.len(), "sigma_x")?;
    check(n, sigma_y.len(), "sigma_y")?;
    if let Some(r) = r {
        check(n, r.len(), "r")?;
    }
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let ri = r.map_or(0.0, |r| r[i]);
        let (sx, sy) = (sigma_x[i], sigma_y[i]);
        if !(x[i].is_finite() && y[i].is_finite()) || sx.is_nan() || sy.is_nan() || ri.is_nan() {
            continue;
        }
        if !(sx > 0.0 && sy > 0.0 && sx.is_finite() && sy.is_finite()) {
            let value = if sx > 0.0 { sy } else { sx };
            return Err(RegressionError::InvalidWeight { index: i, value });
        }
        if ri.abs() > 1.0 {
            return Err(RegressionError::InvalidWeight {
                index: i,
                value: ri,
            });
        }
        // (X, Y, ω(X), ω(Y), r)
        pts.push((x[i], y[i], 1.0 / (sx * sx), 1.0 / (sy * sy), ri));
    }
    let m = pts.len();
    if m < 2 {
        return Err(RegressionError::TooFewPoints {
            n_used: m,
            n_params: 2,
        });
    }

    // Start from the ordinary least-squares slope.
    let (mx, my) = (
        pts.iter().map(|p| p.0).sum::<f64>() / m as f64,
        pts.iter().map(|p| p.1).sum::<f64>() / m as f64,
    );
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    if sxx == 0.0 {
        return Err(RegressionError::Collinear { columns: vec![1] });
    }
    let mut b = sxy / sxx;

    let weights = |b: f64| -> Vec<f64> {
        pts.iter()
            .map(|&(_, _, wx, wy, r)| {
                let alpha = (wx * wy).sqrt();
                wx * wy / (wx + b * b * wy - 2.0 * b * r * alpha)
            })
            .collect()
    };
    let means = |w: &[f64]| -> (f64, f64, f64) {
        let sw: f64 = w.iter().sum();
        let xb = pts.iter().zip(w).map(|(p, w)| w * p.0).sum::<f64>() / sw;
        let yb = pts.iter().zip(w).map(|(p, w)| w * p.1).sum::<f64>() / sw;
        (sw, xb, yb)
    };
    let betas = |b: f64, w: &[f64], xb: f64, yb: f64| -> Vec<f64> {
        pts.iter()
            .zip(w)
            .map(|(&(x, y, wx, wy, r), &w)| {
                let (u, v) = (x - xb, y - yb);
                let alpha = (wx * wy).sqrt();
                w * (u / wy + b * v / wx - (b * u + v) * r / alpha)
            })
            .collect()
    };

    let mut iterations = 0;
    for _ in 0..1000 {
        iterations += 1;
        let w = weights(b);
        let (_, xb, yb) = means(&w);
        let beta = betas(b, &w, xb, yb);
        let (mut num, mut den) = (0.0, 0.0);
        for ((p, w), be) in pts.iter().zip(&w).zip(&beta) {
            num += w * be * (p.1 - yb);
            den += w * be * (p.0 - xb);
        }
        let b_new = num / den;
        if !b_new.is_finite() {
            return Err(RegressionError::Numerical(
                "York iteration diverged".to_string(),
            ));
        }
        let done = (b_new - b).abs() <= 4.0 * f64::EPSILON * b_new.abs();
        b = b_new;
        if done {
            break;
        }
    }

    let w = weights(b);
    let (sw, xb, yb) = means(&w);
    let a = yb - b * xb;
    let beta = betas(b, &w, xb, yb);
    // Adjusted x values xᵢ = X̄ + βᵢ and their weighted mean.
    let x_adj: Vec<f64> = beta.iter().map(|be| xb + be).collect();
    let x_mean = x_adj.iter().zip(&w).map(|(x, w)| w * x).sum::<f64>() / sw;
    let su: f64 = x_adj
        .iter()
        .zip(&w)
        .map(|(x, w)| w * (x - x_mean).powi(2))
        .sum();
    let var_b = 1.0 / su;
    let var_a = 1.0 / sw + x_mean * x_mean * var_b;
    let chi2: f64 = pts
        .iter()
        .zip(&w)
        .map(|(p, w)| w * (p.1 - b * p.0 - a).powi(2))
        .sum();
    Ok(LineFit {
        slope: b,
        intercept: a,
        slope_error: var_b.sqrt(),
        intercept_error: var_a.sqrt(),
        covariance: -x_mean * var_b,
        chi2,
        reduced_chi2: if m > 2 {
            chi2 / (m - 2) as f64
        } else {
            f64::NAN
        },
        n_used: m,
        iterations,
    })
}

/// Deming regression of `y` on `x` with error-variance ratio `lambda = σy² / σx²`
/// (λ = 1: orthogonal regression). Points with a non-finite value are skipped.
///
/// The slope is the root of `sxy b² − (syy − λ sxx) b − λ sxy = 0` with the sign of `sxy`;
/// the standard errors are jackknife (leave-one-out) estimates, NaN for fewer than 3 points.
pub fn deming(x: &[f64], y: &[f64], lambda: f64) -> Result<LineFit, RegressionError> {
    check(x.len(), y.len(), "y")?;
    if !(lambda > 0.0 && lambda.is_finite()) {
        return Err(RegressionError::InvalidWeight {
            index: 0,
            value: lambda,
        });
    }
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .map(|(&x, &y)| (x, y))
        .collect();
    let m = pts.len();
    if m < 2 {
        return Err(RegressionError::TooFewPoints {
            n_used: m,
            n_params: 2,
        });
    }
    let nf = m as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / nf;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / nf;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for &(x, y) in &pts {
        sxx += (x - mx).powi(2);
        syy += (y - my).powi(2);
        sxy += (x - mx) * (y - my);
    }
    let b = deming_slope(sxx, syy, sxy, lambda)?;
    let a = my - b * mx;
    let chi2: f64 = pts
        .iter()
        .map(|&(x, y)| (y - a - b * x).powi(2) / (lambda + b * b))
        .sum();

    // Jackknife with exactly downdated centred sums.
    let (mut slope_error, mut intercept_error, mut covariance) = (f64::NAN, f64::NAN, f64::NAN);
    if m >= 3 {
        let f = nf / (nf - 1.0);
        let mut bs = Vec::with_capacity(m);
        let mut as_ = Vec::with_capacity(m);
        for &(x, y) in &pts {
            let (dx, dy) = (x - mx, y - my);
            let bi = deming_slope(
                sxx - f * dx * dx,
                syy - f * dy * dy,
                sxy - f * dx * dy,
                lambda,
            )?;
            let (mxi, myi) = ((nf * mx - x) / (nf - 1.0), (nf * my - y) / (nf - 1.0));
            bs.push(bi);
            as_.push(myi - bi * mxi);
        }
        let mb = bs.iter().sum::<f64>() / nf;
        let ma = as_.iter().sum::<f64>() / nf;
        let k = (nf - 1.0) / nf;
        let vb: f64 = k * bs.iter().map(|v| (v - mb).powi(2)).sum::<f64>();
        let va: f64 = k * as_.iter().map(|v| (v - ma).powi(2)).sum::<f64>();
        let cab: f64 = k * bs
            .iter()
            .zip(&as_)
            .map(|(b, a)| (b - mb) * (a - ma))
            .sum::<f64>();
        slope_error = vb.sqrt();
        intercept_error = va.sqrt();
        covariance = cab;
    }
    Ok(LineFit {
        slope: b,
        intercept: a,
        slope_error,
        intercept_error,
        covariance,
        chi2,
        reduced_chi2: if m > 2 {
            chi2 / (m - 2) as f64
        } else {
            f64::NAN
        },
        n_used: m,
        iterations: 0,
    })
}

/// The Deming slope from centred sums, without cancellation.
fn deming_slope(sxx: f64, syy: f64, sxy: f64, lambda: f64) -> Result<f64, RegressionError> {
    let d = syy - lambda * sxx;
    let root = d.hypot(2.0 * lambda.sqrt() * sxy);
    if sxy == 0.0 && d >= 0.0 {
        // Vertical line, or no preferred direction at all: the slope is not determined.
        return Err(RegressionError::Collinear { columns: vec![1] });
    }
    Ok(if d >= 0.0 {
        (d + root) / (2.0 * sxy)
    } else {
        2.0 * lambda * sxy / (root - d)
    })
}

fn check(expected: usize, actual: usize, what: &'static str) -> Result<(), RegressionError> {
    if expected == actual {
        Ok(())
    } else {
        Err(RegressionError::LengthMismatch {
            what,
            expected,
            actual,
        })
    }
}
