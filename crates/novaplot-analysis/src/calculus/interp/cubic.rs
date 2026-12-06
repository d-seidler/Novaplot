//! Piecewise cubic Hermite interpolants: the slopes at the knots of cubic splines, Akima,
//! modified Akima and PCHIP, and the evaluation of a Hermite piece.

use super::SplineBoundary;
use crate::calculus::CalculusError;

/// `order`-th derivative at `t` of the cubic with values `y` and slopes `d` at `x[0]`, `x[1]`.
pub(super) fn hermite(x: [f64; 2], y: [f64; 2], d: [f64; 2], t: f64, order: usize) -> f64 {
    let h = x[1] - x[0];
    let m = (y[1] - y[0]) / h;
    // y₀ + d₀u + c₂u² + c₃u³ with u = t − x₀.
    let c2 = (3.0 * m - 2.0 * d[0] - d[1]) / h;
    let c3 = (d[0] + d[1] - 2.0 * m) / (h * h);
    let u = t - x[0];
    match order {
        0 => y[0] + u * (d[0] + u * (c2 + u * c3)),
        1 => d[0] + u * (2.0 * c2 + 3.0 * c3 * u),
        2 => 2.0 * c2 + 6.0 * c3 * u,
        3 => 6.0 * c3,
        _ => 0.0,
    }
}

/// Widths and secant slopes of the segments.
fn secants(xs: &[f64], ys: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let h: Vec<f64> = xs.windows(2).map(|w| w[1] - w[0]).collect();
    let m = ys
        .windows(2)
        .zip(&h)
        .map(|(w, h)| (w[1] - w[0]) / h)
        .collect();
    (h, m)
}

/// Knot slopes of the cubic spline with end conditions `bc`, from the continuity of the
/// second derivative `hᵢsᵢ₋₁ + 2(hᵢ₋₁ + hᵢ)sᵢ + hᵢ₋₁sᵢ₊₁ = 3(hᵢmᵢ₋₁ + hᵢ₋₁mᵢ)` plus the end
/// rows of `scipy.interpolate.CubicSpline`. Needs two points.
pub(super) fn spline_slopes(
    xs: &[f64],
    ys: &[f64],
    bc: SplineBoundary,
) -> Result<Vec<f64>, CalculusError> {
    let n = xs.len();
    let (h, m) = secants(xs, ys);
    match bc {
        SplineBoundary::Periodic => {
            let (a, b) = (ys[0], ys[n - 1]);
            if (a - b).abs() > 1e-12 * a.abs().max(b.abs()).max(1.0) {
                return Err(CalculusError::InvalidParameter(format!(
                    "a periodic spline needs equal first and last y (got {a} and {b})"
                )));
            }
            return Ok(periodic_slopes(&h, &m));
        }
        SplineBoundary::NotAKnot if n == 2 => return Ok(vec![m[0]; 2]),
        SplineBoundary::NotAKnot if n == 3 => {
            // The parabola through the three points.
            let d2 = (m[1] - m[0]) / (xs[2] - xs[0]);
            return Ok(vec![
                m[0] - d2 * h[0],
                m[0] + d2 * h[0],
                m[0] + d2 * (h[0] + 2.0 * h[1]),
            ]);
        }
        _ => {}
    }
    let (mut sub, mut diag, mut sup, mut rhs) =
        (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    for i in 1..n - 1 {
        sub[i] = h[i];
        diag[i] = 2.0 * (h[i - 1] + h[i]);
        sup[i] = h[i - 1];
        rhs[i] = 3.0 * (h[i] * m[i - 1] + h[i - 1] * m[i]);
    }
    match bc {
        SplineBoundary::Natural => {
            (diag[0], sup[0], rhs[0]) = (2.0, 1.0, 3.0 * m[0]);
            (sub[n - 1], diag[n - 1], rhs[n - 1]) = (1.0, 2.0, 3.0 * m[n - 2]);
        }
        SplineBoundary::Clamped { start, end } => {
            (diag[0], sup[0], rhs[0]) = (1.0, 0.0, start);
            (sub[n - 1], diag[n - 1], rhs[n - 1]) = (0.0, 1.0, end);
        }
        // n ≥ 4 here.
        _ => {
            let d = xs[2] - xs[0];
            diag[0] = h[1];
            sup[0] = d;
            rhs[0] = ((h[0] + 2.0 * d) * h[1] * m[0] + h[0] * h[0] * m[1]) / d;
            let d = xs[n - 1] - xs[n - 3];
            sub[n - 1] = d;
            diag[n - 1] = h[n - 3];
            rhs[n - 1] =
                (h[n - 2] * h[n - 2] * m[n - 3] + (2.0 * d + h[n - 2]) * h[n - 3] * m[n - 2]) / d;
        }
    }
    Ok(thomas(&sub, diag, &sup, rhs))
}

/// Solves the tridiagonal system (`sub[0]` and `sup[n − 1]` unused) by the Thomas algorithm.
fn thomas(sub: &[f64], mut diag: Vec<f64>, sup: &[f64], mut rhs: Vec<f64>) -> Vec<f64> {
    let n = diag.len();
    for i in 1..n {
        let w = sub[i] / diag[i - 1];
        diag[i] -= w * sup[i - 1];
        rhs[i] -= w * rhs[i - 1];
    }
    let mut s = vec![0.0; n];
    s[n - 1] = rhs[n - 1] / diag[n - 1];
    for i in (0..n - 1).rev() {
        s[i] = (rhs[i] - sup[i] * s[i + 1]) / diag[i];
    }
    s
}

/// Slopes of the periodic spline: the spline equations for the `M = n − 1` distinct knots
/// with indices taken mod M (a cyclic tridiagonal system, solved by Sherman–Morrison).
fn periodic_slopes(h: &[f64], m: &[f64]) -> Vec<f64> {
    let k = h.len();
    let mut s = match k {
        1 => vec![0.0],
        // Both equations coincide: one slope, as SciPy does for three points.
        2 => vec![(h[0] * m[1] + h[1] * m[0]) / (h[0] + h[1]); 2],
        _ => {
            let prev = |i: usize| (i + k - 1) % k;
            let sub: Vec<f64> = (0..k).map(|i| h[i]).collect();
            let diag: Vec<f64> = (0..k).map(|i| 2.0 * (h[prev(i)] + h[i])).collect();
            let sup: Vec<f64> = (0..k).map(|i| h[prev(i)]).collect();
            let rhs: Vec<f64> = (0..k)
                .map(|i| 3.0 * (h[i] * m[prev(i)] + h[prev(i)] * m[i]))
                .collect();
            // Corners: row 0 has sub[0] at column k − 1, row k − 1 has sup[k − 1] at column 0.
            let (beta, alpha) = (sub[0], sup[k - 1]);
            let gamma = -diag[0];
            let mut d = diag.clone();
            d[0] -= gamma;
            d[k - 1] -= alpha * beta / gamma;
            let x = thomas(&sub, d.clone(), &sup, rhs);
            let mut u = vec![0.0; k];
            u[0] = gamma;
            u[k - 1] = alpha;
            let z = thomas(&sub, d, &sup, u);
            let f = (x[0] + beta * x[k - 1] / gamma) / (1.0 + z[0] + beta * z[k - 1] / gamma);
            x.iter().zip(&z).map(|(x, z)| x - f * z).collect()
        }
    };
    s.push(s[0]);
    s
}

/// Akima slopes like `scipy.interpolate.Akima1DInterpolator`; `modified` gives makima.
///
/// The secants are extended by two on each side linearly (`m₋₁ = 2m₀ − m₁`, …); the slope
/// at point i is `(f₁mᵢ₋₁ + f₂mᵢ)/(f₁ + f₂)` with `f₁ = |mᵢ₊₁ − mᵢ|`, `f₂ = |mᵢ₋₁ − mᵢ₋₂|`
/// (makima adds `|mᵢ₊₁ + mᵢ|/2` and `|mᵢ₋₁ + mᵢ₋₂|/2`), or the mean of the neighbouring
/// secants where both weights vanish.
pub(super) fn akima_slopes(xs: &[f64], ys: &[f64], modified: bool) -> Vec<f64> {
    let n = xs.len();
    let (_, seg) = secants(xs, ys);
    if n == 2 {
        return vec![seg[0]; 2];
    }
    let mut m = vec![0.0; n + 3];
    m[2..n + 1].copy_from_slice(&seg);
    m[1] = 2.0 * m[2] - m[3];
    m[0] = 2.0 * m[1] - m[2];
    m[n + 1] = 2.0 * m[n] - m[n - 1];
    m[n + 2] = 2.0 * m[n + 1] - m[n];
    let weight = |j: usize| {
        let w = (m[j + 1] - m[j]).abs();
        if modified {
            w + 0.5 * (m[j + 1] + m[j]).abs()
        } else {
            w
        }
    };
    let f: Vec<(f64, f64)> = (0..n).map(|i| (weight(i + 2), weight(i))).collect();
    let max = f.iter().map(|(a, b)| a + b).fold(0.0, f64::max);
    f.iter()
        .enumerate()
        .map(|(i, &(f1, f2))| {
            if f1 + f2 > 1e-9 * max {
                (f1 * m[i + 1] + f2 * m[i + 2]) / (f1 + f2)
            } else {
                0.5 * (m[i + 1] + m[i + 2])
            }
        })
        .collect()
}

/// −1, 0 or 1 like `numpy.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// PCHIP slopes like `scipy.interpolate.PchipInterpolator`: 0 at local extrema and flat
/// spots, otherwise the weighted harmonic mean of the neighbouring secants
/// `(w₁ + w₂)/(w₁/mᵢ₋₁ + w₂/mᵢ)` with `w₁ = 2hᵢ + hᵢ₋₁`, `w₂ = hᵢ + 2hᵢ₋₁`; at the ends the
/// shape-preserving three-point formula.
pub(super) fn pchip_slopes(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    let n = xs.len();
    let (h, m) = secants(xs, ys);
    if n == 2 {
        return vec![m[0]; 2];
    }
    let mut d = vec![0.0; n];
    for k in 1..n - 1 {
        if m[k - 1] == 0.0 || m[k] == 0.0 || sign(m[k - 1]) != sign(m[k]) {
            continue;
        }
        let w1 = 2.0 * h[k] + h[k - 1];
        let w2 = h[k] + 2.0 * h[k - 1];
        d[k] = (w1 + w2) / (w1 / m[k - 1] + w2 / m[k]);
    }
    d[0] = pchip_end(h[0], h[1], m[0], m[1]);
    d[n - 1] = pchip_end(h[n - 2], h[n - 3], m[n - 2], m[n - 3]);
    d
}

/// End slope of PCHIP (SciPy's `_edge_case`).
fn pchip_end(h0: f64, h1: f64, m0: f64, m1: f64) -> f64 {
    let d = ((2.0 * h0 + h1) * m0 - h0 * m1) / (h0 + h1);
    if sign(d) != sign(m0) {
        0.0
    } else if sign(m0) != sign(m1) && d.abs() > 3.0 * m0.abs() {
        3.0 * m0
    } else {
        d
    }
}
