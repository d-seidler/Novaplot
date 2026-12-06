//! Single-curve models whose shape is determined by the observations.

use crate::calculus::{Extrapolation, Interp1dMethod, Interpolant, SplineBoundary};

use super::{FitError, FitResult, Status, Weights, check_len, point_weights};

/// Nonparametric model ids stored in fit records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonparametricKind {
    /// Natural cubic smoothing spline.
    SmoothingSpline,
    /// Piecewise straight lines.
    InterpLinear,
    /// Nearest neighbour.
    InterpNearest,
    /// Interpolating cubic spline with not-a-knot boundaries.
    InterpCubic,
    /// Shape-preserving piecewise cubic.
    InterpPchip,
}

impl NonparametricKind {
    /// All nonparametric models in display order.
    pub const ALL: [Self; 5] = [
        Self::SmoothingSpline,
        Self::InterpLinear,
        Self::InterpNearest,
        Self::InterpCubic,
        Self::InterpPchip,
    ];

    /// Stable model id.
    pub fn id(self) -> &'static str {
        match self {
            Self::SmoothingSpline => "SmoothingSpline",
            Self::InterpLinear => "InterpLinear",
            Self::InterpNearest => "InterpNearest",
            Self::InterpCubic => "InterpCubic",
            Self::InterpPchip => "InterpPchip",
        }
    }

    /// Find a model by id, ignoring case.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|k| k.id().eq_ignore_ascii_case(id))
    }

    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            Self::SmoothingSpline => "Smoothing spline",
            Self::InterpLinear => "Linear interpolant",
            Self::InterpNearest => "Nearest interpolant",
            Self::InterpCubic => "Cubic spline interpolant",
            Self::InterpPchip => "PCHIP interpolant",
        }
    }

    /// Explanation of the curve and its options.
    pub fn description(self) -> &'static str {
        match self {
            Self::SmoothingSpline => {
                "Natural cubic smoothing spline. Set p from 0 (weighted line) to 1 (interpolate)."
            }
            Self::InterpLinear => "Straight line segments between data points.",
            Self::InterpNearest => "Value of the nearest data point.",
            Self::InterpCubic => "Interpolating cubic spline with not-a-knot end conditions.",
            Self::InterpPchip => "Shape-preserving piecewise cubic Hermite interpolation.",
        }
    }

    /// The piecewise model used for the fitted knot values.
    pub fn method(self) -> Interp1dMethod {
        match self {
            Self::SmoothingSpline => Interp1dMethod::CubicSpline(SplineBoundary::Natural),
            Self::InterpLinear => Interp1dMethod::Linear,
            Self::InterpNearest => Interp1dMethod::Nearest,
            Self::InterpCubic => Interp1dMethod::CubicSpline(SplineBoundary::NotAKnot),
            Self::InterpPchip => Interp1dMethod::Pchip,
        }
    }
}

/// Default smoothing parameter from the mean spacing h of the distinct, finite X values,
/// p = 1/(1 + h³/6). Two or fewer distinct X values use p = 1 for a linear spline.
pub fn default_smoothing(x: &[f64]) -> f64 {
    let mut x: Vec<_> = x.iter().copied().filter(|x| x.is_finite()).collect();
    x.sort_unstable_by(f64::total_cmp);
    x.dedup();
    default_sorted(&x)
}

fn default_sorted(x: &[f64]) -> f64 {
    if x.len() <= 2 {
        return 1.0;
    }
    let h = (x[x.len() - 1] - x[0]) / (x.len() - 1) as f64;
    1.0 / (1.0 + h.powi(3) / 6.0)
}

/// Fitted interpolant or smoothing spline.
#[derive(Clone, Debug, PartialEq)]
pub struct NonparametricFit {
    curve: Interpolant,
    /// Effective degrees of freedom of a smoothing spline (trace of its smoother).
    pub effective_dof: Option<f64>,
    /// Actual smoothing parameter for a smoothing spline.
    pub smoothing: Option<f64>,
}

impl NonparametricFit {
    /// Fitted piecewise curve, including its knots and their fitted values.
    pub fn curve(&self) -> &Interpolant {
        &self.curve
    }

    /// Evaluates the fitted curve, continuing its end pieces outside the data range.
    pub fn eval(&self, x: &[f64]) -> Vec<f64> {
        self.curve.eval_many(x, Extrapolation::Method)
    }
}

/// Fits a nonparametric model. Coincident X values are grouped by weighted mean.
/// With p in (0, 1) the spline minimizes weighted SSE + ((1 − p)/p) × ∫ f″(x)² dx.
/// Missing points and points of zero weight do not contribute to the fit.
pub fn fit(
    kind: NonparametricKind,
    x: &[f64],
    y: &[f64],
    weights: &Weights,
    smoothing: Option<f64>,
) -> Result<(NonparametricFit, FitResult), FitError> {
    check_len("y", x.len(), y.len())?;
    if smoothing.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
        return Err(FitError::Numerical(
            "smoothing p must be between 0 and 1".into(),
        ));
    }
    let w = point_weights(weights, x.len())?;
    let used = |i: usize| x[i].is_finite() && y[i].is_finite() && w[i].is_finite() && w[i] > 0.0;
    let mut rows: Vec<_> = (0..x.len()).filter(|&i| used(i)).collect();
    rows.sort_unstable_by(|&i, &j| x[i].total_cmp(&x[j]));
    let (mut xs, mut ys, mut ws): (Vec<f64>, Vec<f64>, Vec<f64>) =
        (Vec::new(), Vec::new(), Vec::new());
    for &i in &rows {
        if xs.last() == Some(&x[i]) {
            let last = xs.len() - 1;
            ws[last] += w[i];
            ys[last] += (y[i] - ys[last]) * (w[i] / ws[last]);
        } else {
            xs.push(x[i]);
            ys.push(y[i]);
            ws.push(w[i]);
        }
    }
    let required = if kind == NonparametricKind::InterpNearest {
        1
    } else {
        2
    };
    if xs.len() < required {
        return Err(FitError::NotEnoughData {
            points: xs.len(),
            params: required,
        });
    }
    let p = (kind == NonparametricKind::SmoothingSpline)
        .then(|| smoothing.unwrap_or_else(|| default_sorted(&xs)));
    let (values, trace) = match p {
        Some(0.0) => (weighted_line(&xs, &ys, &ws), 2.0),
        Some(p) if p < 1.0 && xs.len() > 2 => smooth(&xs, &ys, &ws, p)?,
        _ => (ys, xs.len() as f64),
    };
    if values.iter().any(|v| !v.is_finite()) {
        return Err(FitError::Numerical("fitted values overflowed".into()));
    }
    let curve = Interpolant::new(&xs, &values, kind.method())
        .map_err(|e| FitError::Numerical(e.to_string()))?;
    let fitted = NonparametricFit {
        curve,
        effective_dof: p.map(|_| trace),
        smoothing: p,
    };

    let total_w: f64 = rows.iter().map(|&i| w[i]).sum();
    let mean: f64 = rows.iter().map(|&i| w[i] / total_w * y[i]).sum();
    let tss: f64 = rows.iter().map(|&i| w[i] * (y[i] - mean).powi(2)).sum();
    let residuals: Vec<_> = (0..x.len())
        .map(|i| {
            if used(i) {
                y[i] - fitted.curve.eval(x[i], Extrapolation::Method)
            } else {
                f64::NAN
            }
        })
        .collect();
    let rss: f64 = rows.iter().map(|&i| residuals[i].powi(2)).sum();
    let chi2: f64 = rows.iter().map(|&i| w[i] * residuals[i].powi(2)).sum();
    if !(rss.is_finite() && chi2.is_finite()) {
        return Err(FitError::Numerical(
            "the sum of squared residuals overflowed".into(),
        ));
    }
    let dfe = rows.len() as f64 - trace;
    let variance = if dfe > 0.0 { chi2 / dfe } else { f64::NAN };
    let r_squared = if tss > 0.0 {
        1.0 - chi2 / tss
    } else {
        f64::from(chi2 == 0.0)
    };
    Ok((
        fitted,
        FitResult {
            params: vec![],
            std_errors: vec![],
            covariance: vec![],
            leverage: vec![],
            studentised: vec![],
            correlation: vec![],
            chi2,
            reduced_chi2: variance,
            dof: dfe as usize,
            r_squared,
            adj_r_squared: f64::NAN,
            rss,
            aic: f64::NAN,
            aicc: f64::NAN,
            bic: f64::NAN,
            residuals,
            iterations: 0,
            evaluations: 0,
            status: Status::NoFreeParameters,
            fixed: vec![],
            at_bound: vec![],
            n_used: rows.len(),
            rank: 0,
            dependent: vec![],
            noise_variance: variance,
            robust_weights: Vec::new(),
            robust_iterations: 0,
            robust_converged: true,
        },
    ))
}

fn weighted_line(x: &[f64], y: &[f64], w: &[f64]) -> Vec<f64> {
    let total: f64 = w.iter().sum();
    let span = x[x.len() - 1] - x[0];
    let u: Vec<_> = x.iter().map(|xj| (xj - x[0]) / span).collect();
    let mean = |v: &[f64]| v.iter().zip(w).map(|(v, w)| v * (w / total)).sum::<f64>();
    let (um, ym) = (mean(&u), mean(y));
    let uu: f64 = u.iter().zip(w).map(|(u, w)| w * (u - um).powi(2)).sum();
    let uy: f64 = u
        .iter()
        .zip(y)
        .zip(w)
        .map(|((u, y), w)| w * (u - um) * (y - ym))
        .sum();
    u.iter().map(|u| ym + (uy / uu) * (u - um)).collect()
}

// The natural spline roughness penalty is Q R⁻¹ Qᵀ. Each column of Q takes a difference
// of adjacent secant slopes; R has diagonal (h_i + h_{i+1})/3 and off-diagonal h_{i+1}/6.
// Solve (α R + β Qᵀ W⁻¹ Q)c = Qᵀ y, f = y − β W⁻¹ Q c. The coefficients α, β absorb
// λ = (1-p)/p and the cube of the X rescaling. All matrices in the solve have bandwidth 2.
fn smooth(x: &[f64], y: &[f64], w: &[f64], p: f64) -> Result<(Vec<f64>, f64), FitError> {
    let n = x.len() - 2;
    let span = x[x.len() - 1] - x[0];
    let h: Vec<_> = x.windows(2).map(|t| (t[1] - t[0]) / span).collect();
    let log_ratio = (1.0 - p).ln() - p.ln() - 3.0 * span.ln();
    let alpha = (-log_ratio.max(0.0)).exp();
    let beta = log_ratio.min(0.0).exp();
    let q: Vec<_> = h
        .windows(2)
        .map(|h| {
            let (a, b) = (1.0 / h[0], 1.0 / h[1]);
            [a, -a - b, b]
        })
        .collect();

    // Each row stores the diagonal and two lower diagonals.
    let mut a = vec![[0.0; 3]; n];
    let mut rhs = vec![0.0; n];
    for i in 0..n {
        for k in 0..=i.min(2) {
            let product: f64 = (0..3 - k)
                .map(|j| q[i][j] * (beta / w[i + j]) * q[i - k][j + k])
                .sum();
            a[i][k] = product
                + alpha
                    * match k {
                        0 => (h[i] + h[i + 1]) / 3.0,
                        1 => h[i] / 6.0,
                        _ => 0.0,
                    };
        }
        rhs[i] = (y[i + 2] - y[i + 1]) / h[i + 1] - (y[i + 1] - y[i]) / h[i];
    }

    // In-place LDLᵀ factorization and forward/back substitution.
    for i in 0..n {
        if i >= 2 {
            a[i][2] /= a[i - 2][0];
            a[i][1] -= a[i][2] * a[i - 2][0] * a[i - 1][1];
        }
        if i >= 1 {
            a[i][1] /= a[i - 1][0];
        }
        for k in 1..=i.min(2) {
            a[i][0] -= a[i][k].powi(2) * a[i - k][0];
            rhs[i] -= a[i][k] * rhs[i - k];
        }
        if !(a[i][0] > 0.0 && a[i][0].is_finite()) {
            return Err(FitError::Numerical(
                "smoothing spline system is singular".into(),
            ));
        }
    }
    for i in (0..n).rev() {
        rhs[i] /= a[i][0];
        for k in 1..=(n - 1 - i).min(2) {
            rhs[i] -= a[i + k][k] * rhs[i + k];
        }
    }
    let mut fit = y.to_vec();
    for i in 0..n {
        for j in 0..3 {
            fit[i + j] -= (beta / w[i + j]) * q[i][j] * rhs[i];
        }
    }

    // Selected inverse: only the inverse entries on the factor's band are needed.
    // tr(S) = n_points − tr(A⁻¹ β Qᵀ W⁻¹ Q) = 2 + α tr(A⁻¹ R).
    let mut inv = vec![[0.0; 3]; n];
    let mut trace = 2.0;
    for i in (0..n).rev() {
        let width = (n - 1 - i).min(2);
        for j in (0..=width).rev() {
            inv[i][j] = if j == 0 { 1.0 / a[i][0] } else { 0.0 };
            for k in 1..=width {
                inv[i][j] -= a[i + k][k] * inv[i + j.min(k)][j.abs_diff(k)];
            }
        }
        trace += alpha * inv[i][0] * (h[i] + h[i + 1]) / 3.0;
        if width > 0 {
            trace += alpha * inv[i][1] * h[i + 1] / 3.0;
        }
    }
    Ok((fit, trace.clamp(2.0, x.len() as f64)))
}
