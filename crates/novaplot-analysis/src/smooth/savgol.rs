//! Savitzky–Golay smoothing and differentiation.

use super::{SmoothError, half_window};

/// Weights `w` such that `Σ wᵢ yᵢ` is the `deriv`-th derivative at `t0` of the least-squares
/// polynomial of degree `order` through the points `(tsᵢ, yᵢ)`.
///
/// Solved by modified Gram–Schmidt QR (with one reorthogonalisation) of the Vandermonde
/// matrix: with `A = QR`, `w = Q R⁻ᵀ v` where `v` holds the derivatives of the monomials at
/// `t0`. `ts` should be scaled to about `[−1, 1]`. `None` if the points cannot determine a
/// polynomial of that degree.
fn ls_weights(ts: &[f64], order: usize, deriv: usize, t0: f64) -> Option<Vec<f64>> {
    let m = ts.len();
    let k = order + 1;
    if m < k {
        return None;
    }
    let mut q: Vec<Vec<f64>> = (0..k)
        .map(|j| ts.iter().map(|&t| t.powi(j as i32)).collect())
        .collect();
    let mut r = vec![0.0; k * k];
    for j in 0..k {
        let (done, rest) = q.split_at_mut(j);
        let qj = &mut rest[0];
        let norm0 = qj.iter().map(|v| v * v).sum::<f64>().sqrt();
        for _ in 0..2 {
            for (i, qi) in done.iter().enumerate() {
                let dot: f64 = qi.iter().zip(qj.iter()).map(|(a, b)| a * b).sum();
                r[i * k + j] += dot;
                for (b, a) in qj.iter_mut().zip(qi) {
                    *b -= dot * a;
                }
            }
        }
        let norm = qj.iter().map(|v| v * v).sum::<f64>().sqrt();
        if norm.is_nan() || norm <= 1e-10 * norm0 {
            return None;
        }
        r[j * k + j] = norm;
        for v in qj.iter_mut() {
            *v /= norm;
        }
    }
    // v_j = dᵈ/dtᵈ tʲ at t0.
    let v: Vec<f64> = (0..k)
        .map(|j| {
            if j < deriv {
                0.0
            } else {
                let falling: f64 = ((j - deriv + 1)..=j).map(|f| f as f64).product();
                falling * t0.powi((j - deriv) as i32)
            }
        })
        .collect();
    // Rᵀ z = v by forward substitution.
    let mut z = vec![0.0; k];
    for j in 0..k {
        let s: f64 = (0..j).map(|i| r[i * k + j] * z[i]).sum();
        z[j] = (v[j] - s) / r[j * k + j];
    }
    Some(
        (0..m)
            .map(|row| (0..k).map(|j| q[j][row] * z[j]).sum())
            .collect(),
    )
}

/// Checks the Savitzky–Golay parameters and returns the half window.
fn check(window: usize, order: usize, deriv: usize, delta: f64) -> Result<usize, SmoothError> {
    let h = half_window(window)?;
    if order >= window {
        return Err(SmoothError::InvalidParameter(format!(
            "polynomial order must be less than the window ({window}), got {order}"
        )));
    }
    if deriv > 2 || deriv > order {
        return Err(SmoothError::InvalidParameter(format!(
            "derivative order must be 0–2 and at most the polynomial order ({order}), got {deriv}"
        )));
    }
    if !(delta > 0.0 && delta.is_finite()) {
        return Err(SmoothError::InvalidParameter(format!(
            "x spacing must be positive, got {delta}"
        )));
    }
    Ok(h)
}

/// Savitzky–Golay filter coefficients for evaluating at offset `pos` (in samples, `−h..=h`)
/// from the window centre; `pos = 0` gives the classic convolution coefficients, listed
/// from the leftmost to the rightmost window point (like SciPy's
/// `savgol_coeffs(window, order, deriv, delta, pos = h + pos, use = "dot")`).
pub fn savgol_coeffs(
    window: usize,
    order: usize,
    deriv: usize,
    delta: f64,
    pos: isize,
) -> Result<Vec<f64>, SmoothError> {
    let h = check(window, order, deriv, delta)?;
    if pos.unsigned_abs() > h {
        return Err(SmoothError::InvalidParameter(format!(
            "evaluation offset must be within ±{h}, got {pos}"
        )));
    }
    let s = h.max(1) as f64;
    let ts: Vec<f64> = (0..window).map(|i| (i as f64 - h as f64) / s).collect();
    let scale = (s * delta).powi(deriv as i32);
    let w = ls_weights(&ts, order, deriv, pos as f64 / s).ok_or(SmoothError::TooFewPoints {
        needed: order + 1,
        got: window,
    })?;
    Ok(w.into_iter().map(|c| c / scale).collect())
}

/// Savitzky–Golay smoothing (`deriv = 0`) or differentiation (`deriv` 1 or 2) of uniformly
/// spaced `y` with x spacing `delta`.
///
/// Fits a polynomial of degree `order` to each `window` (odd) of points by least squares and
/// evaluates it (or its derivative) at the centre. Near the ends the polynomial fitted to
/// the first or last full window is evaluated at the end points, like SciPy's
/// `savgol_filter(…, mode = "interp")`; the data must therefore have at least `window`
/// points. Windows containing non-finite values are fitted to their finite points only;
/// the output is NaN if fewer than `order + 1` remain.
pub fn savitzky_golay(
    y: &[f64],
    window: usize,
    order: usize,
    deriv: usize,
    delta: f64,
) -> Result<Vec<f64>, SmoothError> {
    let h = check(window, order, deriv, delta)?;
    let n = y.len();
    if n < window {
        return Err(SmoothError::TooFewPoints {
            needed: window,
            got: n,
        });
    }
    let s = h.max(1) as f64;
    let ts: Vec<f64> = (0..window).map(|i| (i as f64 - h as f64) / s).collect();
    let scale = (s * delta).powi(deriv as i32);
    // Full-window weights for each evaluation offset −h..=h, computed on first use.
    let mut cache: Vec<Option<Vec<f64>>> = vec![None; window];
    let mut finite_ts = Vec::with_capacity(window);
    let mut finite_y = Vec::with_capacity(window);
    // `bad[k]`: number of non-finite values among the first k, so whether a window is all
    // finite costs O(1) instead of a pass over the window.
    let mut bad = Vec::with_capacity(n + 1);
    bad.push(0usize);
    for v in y {
        bad.push(bad.last().copied().unwrap_or(0) + usize::from(!v.is_finite()));
    }
    let out = (0..n)
        .map(|i| {
            let start = i.saturating_sub(h).min(n - window);
            let pos = i as f64 - (start + h) as f64;
            let win = &y[start..start + window];
            let t0 = pos / s;
            let value = if bad[start + window] == bad[start] {
                let slot = &mut cache[(pos + h as f64) as usize];
                let w = slot.get_or_insert_with(|| {
                    ls_weights(&ts, order, deriv, t0).expect("full window determines the fit")
                });
                w.iter().zip(win).map(|(a, b)| a * b).sum()
            } else {
                finite_ts.clear();
                finite_y.clear();
                for (&t, &v) in ts.iter().zip(win).filter(|(_, v)| v.is_finite()) {
                    finite_ts.push(t);
                    finite_y.push(v);
                }
                match ls_weights(&finite_ts, order, deriv, t0) {
                    Some(w) => w.iter().zip(&finite_y).map(|(a, b)| a * b).sum(),
                    None => f64::NAN,
                }
            };
            value / scale
        })
        .collect();
    Ok(out)
}
