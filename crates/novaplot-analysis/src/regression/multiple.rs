//! Multiple linear regression with several X columns (FIT-12, WP-304): the [`regress`]
//! report plus collinearity diagnostics, partial leverage data and joint confidence
//! ellipses of two coefficients.
//!
//! - **VIF** of predictor k is `1 / (1 − R²ₖ)` with `R²ₖ` from regressing `xₖ` on the other
//!   predictors (with the model's intercept setting, weights and used rows).
//! - **Partial leverage** (added-variable) data of predictor k are the residuals of `y` and
//!   of `xₖ` after regressing each on the other predictors; by the Frisch–Waugh–Lovell theorem
//!   the slope of these residuals through the origin is the coefficient `bₖ` of the full model.
//! - **Confidence ellipse** of coefficients (i, j) at level α is the joint region
//!   `(β − b)ᵀ C⁻¹ (β − b) ≤ 2 F₂,ᵥ(α)` with `C` the 2 × 2 covariance block and ν the residual
//!   degrees of freedom; its semi-axes are `√(2F λ)` for the eigenvalues λ of `C`.

use super::{Design, Regression, RegressionError, RegressionOptions, regress};

/// Result of [`multiple_regression`].
#[derive(Clone, Debug)]
pub struct MultipleRegression {
    /// The regression report (coefficients in the order intercept (if any), x₁, …, x_m).
    pub regression: Regression,
    /// Variance inflation factor per predictor (1 for orthogonal predictors).
    pub vif: Vec<f64>,
    /// Tolerance `1 / VIF` per predictor.
    pub tolerance: Vec<f64>,
}

/// Fits `y = a + Σ bₖ xₖ` (or without intercept) and computes the VIFs. Rows with a
/// non-finite value, or a NaN or zero weight, are skipped as in [`regress`].
pub fn multiple_regression(
    xs: &[&[f64]],
    y: &[f64],
    intercept: bool,
    opts: &RegressionOptions,
) -> Result<MultipleRegression, RegressionError> {
    let design = Design::multiple(xs, intercept);
    let regression = regress(&design, y, opts)?;
    let (cols, _, w) = used_rows(xs, y, opts);
    let mut vif = Vec::with_capacity(xs.len());
    for k in 0..xs.len() {
        let others: Vec<&[f64]> = (0..xs.len())
            .filter(|&j| j != k)
            .map(|j| cols[j].as_slice())
            .collect();
        let v = if others.is_empty() {
            1.0
        } else {
            let aux = RegressionOptions {
                weights: Some(w.clone()),
                ..RegressionOptions::default()
            };
            match regress(&Design::multiple(&others, intercept), &cols[k], &aux) {
                Ok(r) => 1.0 / (1.0 - r.r_squared).max(0.0),
                Err(RegressionError::Collinear { .. }) => f64::INFINITY,
                Err(e) => return Err(e),
            }
        };
        vif.push(v);
    }
    let tolerance = vif.iter().map(|v| 1.0 / v).collect();
    Ok(MultipleRegression {
        regression,
        vif,
        tolerance,
    })
}

/// Partial leverage (added-variable) data of one predictor.
#[derive(Clone, Debug, PartialEq)]
pub struct PartialLeverage {
    /// Residuals of `xₖ` regressed on the other predictors, per input row (NaN if skipped).
    pub x: Vec<f64>,
    /// Residuals of `y` regressed on the other predictors, per input row (NaN if skipped).
    pub y: Vec<f64>,
    /// Slope of `y` on `x` through the origin (weighted), equal to `bₖ` of the full model.
    pub slope: f64,
}

/// Partial leverage data of predictor `k` (0-based among `xs`) for the model
/// `y = a + Σ bⱼ xⱼ` (or without intercept).
pub fn partial_leverage(
    xs: &[&[f64]],
    y: &[f64],
    k: usize,
    intercept: bool,
    opts: &RegressionOptions,
) -> Result<PartialLeverage, RegressionError> {
    if k >= xs.len() {
        return Err(RegressionError::LengthMismatch {
            what: "predictor index",
            expected: xs.len(),
            actual: k,
        });
    }
    // Validate like the full model (lengths, weights, collinearity).
    regress(&Design::multiple(xs, intercept), y, opts)?;
    let (cols, rows, w) = used_rows(xs, y, opts);
    let yu: Vec<f64> = rows.iter().map(|&i| y[i]).collect();
    let others: Vec<&[f64]> = (0..xs.len())
        .filter(|&j| j != k)
        .map(|j| cols[j].as_slice())
        .collect();
    let residuals = |target: &[f64]| -> Result<Vec<f64>, RegressionError> {
        if others.is_empty() && !intercept {
            return Ok(target.to_vec());
        }
        let aux = RegressionOptions {
            weights: Some(w.clone()),
            ..RegressionOptions::default()
        };
        Ok(regress(&Design::multiple(&others, intercept), target, &aux)?.residuals)
    };
    let ex = residuals(&cols[k])?;
    let ey = residuals(&yu)?;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for r in 0..rows.len() {
        sxy += w[r] * ex[r] * ey[r];
        sxx += w[r] * ex[r] * ex[r];
    }
    let mut x = vec![f64::NAN; y.len()];
    let mut yo = vec![f64::NAN; y.len()];
    for (r, &i) in rows.iter().enumerate() {
        x[i] = ex[r];
        yo[i] = ey[r];
    }
    Ok(PartialLeverage {
        x,
        y: yo,
        slope: sxy / sxx,
    })
}

/// The predictor columns, row indices and weights of the rows [`regress`] uses.
fn used_rows(
    xs: &[&[f64]],
    y: &[f64],
    opts: &RegressionOptions,
) -> (Vec<Vec<f64>>, Vec<usize>, Vec<f64>) {
    let weight = |i: usize| opts.weights.as_ref().map_or(1.0, |w| w[i]);
    let rows: Vec<usize> = (0..y.len())
        .filter(|&i| {
            let w = weight(i);
            w > 0.0
                && w.is_finite()
                && y[i].is_finite()
                && xs.iter().all(|c| c.get(i).is_some_and(|v| v.is_finite()))
        })
        .collect();
    let cols = xs
        .iter()
        .map(|c| rows.iter().map(|&i| c[i]).collect())
        .collect();
    let w = rows.iter().map(|&i| weight(i)).collect();
    (cols, rows, w)
}

/// A joint confidence ellipse of two estimates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfidenceEllipse {
    /// The estimates (centre of the ellipse).
    pub center: [f64; 2],
    /// Semi-axis along the major direction.
    pub semi_major: f64,
    /// Semi-axis along the minor direction.
    pub semi_minor: f64,
    /// Angle of the major axis against the first coordinate axis, radians in (−π/2, π/2].
    pub angle: f64,
    /// Radius factor √(2F) of the region `(β − b)ᵀ C⁻¹ (β − b) ≤ scale²`.
    pub scale: f64,
    /// The 2 × 2 covariance (row-major) the ellipse was built from.
    pub covariance: [f64; 4],
}

impl ConfidenceEllipse {
    /// The ellipse for estimates `center`, covariance `cov` (row-major 2 × 2), residual
    /// degrees of freedom `dof` and level (e.g. 0.95). `None` for dof = 0, a level outside
    /// (0, 1) or a covariance that is not positive semi-definite.
    pub fn new(center: [f64; 2], cov: [f64; 4], dof: usize, level: f64) -> Option<Self> {
        if dof == 0 || !(level > 0.0 && level < 1.0) {
            return None;
        }
        let (a, c, d) = (cov[0], 0.5 * (cov[1] + cov[2]), cov[3]);
        let mid = 0.5 * (a + d);
        let rad = (0.5 * (a - d)).hypot(c);
        let (l1, l2) = (mid + rad, mid - rad);
        if l2.is_nan() || l2 < -1e-15 * l1.abs() || !l1.is_finite() {
            return None;
        }
        // F(2, ν) has the closed-form tail (1 + 2x/ν)^(−ν/2).
        let nu = dof as f64;
        let f = 0.5 * nu * ((1.0 - level).powf(-2.0 / nu) - 1.0);
        let scale = (2.0 * f).sqrt();
        Some(Self {
            center,
            semi_major: scale * l1.sqrt(),
            semi_minor: scale * l2.max(0.0).sqrt(),
            angle: 0.5 * (2.0 * c).atan2(a - d),
            scale,
            covariance: cov,
        })
    }

    /// `n` points on the boundary, counter-clockwise from the end of the major axis.
    pub fn points(&self, n: usize) -> Vec<[f64; 2]> {
        let (s, c) = self.angle.sin_cos();
        (0..n)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / n as f64;
                let (u, v) = (self.semi_major * t.cos(), self.semi_minor * t.sin());
                [
                    self.center[0] + u * c - v * s,
                    self.center[1] + u * s + v * c,
                ]
            })
            .collect()
    }

    /// Whether `point` lies inside or on the ellipse.
    pub fn contains(&self, point: [f64; 2]) -> bool {
        let (dx, dy) = (point[0] - self.center[0], point[1] - self.center[1]);
        let (s, c) = self.angle.sin_cos();
        let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
        let q = |w: f64, axis: f64| {
            if axis > 0.0 {
                (w / axis).powi(2)
            } else if w == 0.0 {
                0.0
            } else {
                f64::INFINITY
            }
        };
        q(u, self.semi_major) + q(v, self.semi_minor) <= 1.0 + 1e-12
    }
}

/// The joint confidence ellipse of coefficients `i` and `j` of `reg` at `level`.
pub fn confidence_ellipse(
    reg: &Regression,
    i: usize,
    j: usize,
    level: f64,
) -> Option<ConfidenceEllipse> {
    let p = reg.coefficients.len();
    if i >= p || j >= p || i == j {
        return None;
    }
    let c = &reg.covariance;
    ConfidenceEllipse::new(
        [reg.coefficients[i], reg.coefficients[j]],
        [c[i * p + i], c[i * p + j], c[j * p + i], c[j * p + j]],
        reg.dof,
        level,
    )
}
