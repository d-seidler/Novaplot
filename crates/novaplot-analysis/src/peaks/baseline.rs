//! Baselines (PK-01): anchor points, asymmetric least squares, polynomial with clipping,
//! rubber band.

use super::{PeakError, ascending, check_lengths, require};
use crate::smooth::{Edge, SmoothError, moving_average};

/// How anchor points are connected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Interpolation {
    /// Straight lines between neighbouring anchors.
    #[default]
    Linear,
    /// A natural cubic spline (zero curvature at the outermost anchors); with fewer than
    /// three anchors the same as [`Interpolation::Linear`].
    Spline,
}

/// The finite `(x, y)` pairs in ascending x order; fails if x is not monotonic.
fn sorted_points(x: &[f64], y: &[f64]) -> Result<Vec<(f64, f64)>, PeakError> {
    check_lengths(x, y)?;
    let up = ascending(x)?;
    let mut pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b))
        .collect();
    if !up {
        pts.reverse();
    }
    Ok(pts)
}

/// A piecewise linear or natural cubic spline curve through knots with ascending x.
struct Curve {
    x: Vec<f64>,
    y: Vec<f64>,
    /// Second derivatives at the knots (spline only).
    m: Option<Vec<f64>>,
}

impl Curve {
    /// Curve through `pts` (ascending x, distinct, at least one).
    fn new(pts: &[(f64, f64)], spline: bool) -> Self {
        let x: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let y: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let m = (spline && pts.len() >= 3).then(|| natural_spline(&x, &y));
        Curve { x, y, m }
    }

    /// Value at `xq`; outside the knots a straight line with the end slope.
    fn eval(&self, xq: f64) -> f64 {
        let n = self.x.len();
        if !xq.is_finite() {
            return f64::NAN;
        }
        if n == 1 {
            return self.y[0];
        }
        let (kx, ky) = (&self.x, &self.y);
        let j = kx.partition_point(|&k| k <= xq).clamp(1, n - 1) - 1;
        let h = kx[j + 1] - kx[j];
        let slope = (ky[j + 1] - ky[j]) / h;
        let Some(m) = &self.m else {
            return ky[j] + (xq - kx[j]) * slope;
        };
        if xq < kx[0] {
            // S'(x₀) with M₀ = 0.
            return ky[0] + (xq - kx[0]) * (slope - h * m[1] / 6.0);
        }
        if xq > kx[n - 1] {
            // S'(xₙ₋₁) with Mₙ₋₁ = 0.
            return ky[n - 1] + (xq - kx[n - 1]) * (slope + h * m[n - 2] / 6.0);
        }
        let a = (kx[j + 1] - xq) / h;
        let b = 1.0 - a;
        a * ky[j]
            + b * ky[j + 1]
            + ((a * a * a - a) * m[j] + (b * b * b - b) * m[j + 1]) * h * h / 6.0
    }
}

/// Second derivatives of the natural cubic spline through `(x, y)` (at least 3 knots).
fn natural_spline(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = x.len();
    let mut m = vec![0.0; n];
    // Tridiagonal system for M₁…Mₙ₋₂, solved by the Thomas algorithm.
    let mut diag = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    let mut upper = vec![0.0; n];
    for i in 1..n - 1 {
        let (h0, h1) = (x[i] - x[i - 1], x[i + 1] - x[i]);
        diag[i] = 2.0 * (h0 + h1);
        upper[i] = h1;
        rhs[i] = 6.0 * ((y[i + 1] - y[i]) / h1 - (y[i] - y[i - 1]) / h0);
        if i > 1 {
            let f = h0 / diag[i - 1];
            diag[i] -= f * upper[i - 1];
            rhs[i] -= f * rhs[i - 1];
        }
    }
    for i in (1..n - 1).rev() {
        m[i] = (rhs[i] - upper[i] * m[i + 1]) / diag[i];
    }
    m
}

/// Anchor points read from the data at the x values `at`: the data is interpolated
/// linearly between neighbouring points (and held constant beyond its ends).
pub fn anchors_at(x: &[f64], y: &[f64], at: &[f64]) -> Result<Vec<(f64, f64)>, PeakError> {
    let pts = sorted_points(x, y)?;
    if pts.is_empty() {
        return Err(PeakError::TooFewPoints { needed: 1, got: 0 });
    }
    require(at.iter().all(|a| a.is_finite()), || {
        "anchor x values must be finite".into()
    })?;
    // The curve needs distinct knots: points with equal x become one with their mean y (a
    // repeated last x gave NaN).
    let mut knots: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for run in pts.chunk_by(|a, b| a.0 == b.0) {
        let mean = run.iter().map(|p| p.1).sum::<f64>() / run.len() as f64;
        knots.push((run[0].0, mean));
    }
    let data = Curve::new(&knots, false);
    let (lo, hi) = (knots[0].0, knots[knots.len() - 1].0);
    Ok(at
        .iter()
        .map(|&a| (a, data.eval(a.clamp(lo, hi))))
        .collect())
}

/// Automatic anchor points: at most `n` (≥ 2) local minima of the data smoothed by a
/// centred moving average over `window` points (odd; 1 = no smoothing).
///
/// The local minima of the smoothed data (including its first and last point) are the
/// candidates. If there are more than `n`, the data is split into `n` parts with equally
/// many points and the lowest candidate in each part is kept. Each part should therefore
/// be wider than the widest peak. Returns `(x, smoothed y)` pairs in ascending x.
pub fn auto_anchors(
    x: &[f64],
    y: &[f64],
    n: usize,
    window: usize,
) -> Result<Vec<(f64, f64)>, PeakError> {
    require(n >= 2, || format!("number of anchors must be ≥ 2, got {n}"))?;
    let pts = sorted_points(x, y)?;
    let m = pts.len();
    if m < 2 {
        return Err(PeakError::TooFewPoints { needed: 2, got: m });
    }
    let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let s = moving_average(&ys, window, Edge::Shrink).map_err(|e| match e {
        SmoothError::InvalidWindow(w) => {
            PeakError::InvalidParameter(format!("window must be an odd number ≥ 1, got {w}"))
        }
        other => PeakError::InvalidParameter(other.to_string()),
    })?;
    let candidates: Vec<usize> = (0..m)
        .filter(|&j| (j == 0 || s[j] <= s[j - 1]) && (j == m - 1 || s[j] <= s[j + 1]))
        .collect();
    let chosen: Vec<usize> = if candidates.len() <= n {
        candidates
    } else {
        (0..n)
            .filter_map(|k| {
                let (from, to) = (k * m / n, (k + 1) * m / n);
                candidates
                    .iter()
                    .copied()
                    .filter(|&j| (from..to).contains(&j))
                    .min_by(|&a, &b| s[a].total_cmp(&s[b]))
            })
            .collect()
    };
    Ok(chosen.into_iter().map(|j| (pts[j].0, s[j])).collect())
}

/// Baseline through the anchor points `(x, y)`, evaluated at every `x`.
///
/// Anchors may be given in any order; of anchors with equal x only the first is used.
/// Outside the anchors the baseline continues as a straight line with the slope at the
/// outermost anchor (for a single anchor: constant).
pub fn anchor_baseline(
    x: &[f64],
    anchors: &[(f64, f64)],
    interpolation: Interpolation,
) -> Result<Vec<f64>, PeakError> {
    require(
        anchors.iter().all(|a| a.0.is_finite() && a.1.is_finite()),
        || "anchor points must be finite".into(),
    )?;
    let mut pts = anchors.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    pts.dedup_by(|b, a| a.0 == b.0);
    if pts.is_empty() {
        return Err(PeakError::TooFewPoints { needed: 1, got: 0 });
    }
    let curve = Curve::new(&pts, interpolation == Interpolation::Spline);
    Ok(x.iter().map(|&v| curve.eval(v)).collect())
}

/// Parameters of the asymmetric least squares baseline ([`als`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlsOptions {
    /// Smoothness penalty λ (> 0); larger values give a stiffer baseline. Typical 10²–10⁹.
    pub lambda: f64,
    /// Asymmetry p (0 < p < 1): the weight of points above the baseline, `1 − p` below it.
    /// Typical 0.001–0.05.
    pub p: f64,
    /// Maximum number of re-weighting iterations (≥ 1); stops early once the weights no
    /// longer change.
    pub iterations: usize,
}

impl Default for AlsOptions {
    fn default() -> Self {
        AlsOptions {
            lambda: 1e5,
            p: 0.01,
            iterations: 10,
        }
    }
}

/// Asymmetric least squares baseline (Eilers & Boelens 2005) of evenly spaced `y`.
///
/// Minimises `Σ wᵢ (yᵢ − zᵢ)² + λ Σ (zᵢ − 2zᵢ₊₁ + zᵢ₊₂)²` with `wᵢ = p` where `yᵢ > zᵢ` and
/// `1 − p` elsewhere, starting from equal weights. Each iteration solves the pentadiagonal
/// system `(W + λDᵀD) z = W y` by a banded LDLᵀ factorisation in `O(n)`. Non-finite values
/// get weight 0, so the baseline bridges them.
pub fn als(y: &[f64], opts: &AlsOptions) -> Result<Vec<f64>, PeakError> {
    let AlsOptions {
        lambda,
        p,
        iterations,
    } = *opts;
    require(lambda > 0.0 && lambda.is_finite(), || {
        format!("lambda must be positive, got {lambda}")
    })?;
    require(p > 0.0 && p < 1.0, || {
        format!("asymmetry p must be between 0 and 1, got {p}")
    })?;
    require(iterations >= 1, || "iterations must be ≥ 1".into())?;
    let n = y.len();
    let finite = y.iter().filter(|v| v.is_finite()).count();
    if finite < 2 {
        return Err(PeakError::TooFewPoints {
            needed: 2,
            got: finite,
        });
    }
    // λDᵀD for second differences: main diagonal and the two upper off-diagonals.
    let mut d0 = vec![0.0; n];
    let mut d1 = vec![0.0; n];
    let mut d2 = vec![0.0; n];
    for r in 0..n.saturating_sub(2) {
        d0[r] += lambda;
        d0[r + 1] += 4.0 * lambda;
        d0[r + 2] += lambda;
        d1[r] -= 2.0 * lambda;
        d1[r + 1] -= 2.0 * lambda;
        d2[r] += lambda;
    }
    let mut w: Vec<f64> = y
        .iter()
        .map(|v| if v.is_finite() { 1.0 } else { 0.0 })
        .collect();
    let mut z = vec![0.0; n];
    let mut diag = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    for _ in 0..iterations {
        for i in 0..n {
            diag[i] = d0[i] + w[i];
            rhs[i] = if w[i] > 0.0 { w[i] * y[i] } else { 0.0 };
        }
        solve_pentadiagonal(&mut diag, &mut d1.clone(), &d2, &mut rhs, &mut z);
        let mut changed = false;
        for i in 0..n {
            if !y[i].is_finite() {
                continue;
            }
            let new = if y[i] > z[i] { p } else { 1.0 - p };
            changed |= new != w[i];
            w[i] = new;
        }
        if !changed {
            break;
        }
    }
    Ok(z)
}

/// Parameters of the asymmetrically reweighted penalized least squares baseline ([`arpls`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArplsOptions {
    /// Smoothness penalty λ (> 0), as for [`als`]; larger values give a stiffer baseline.
    pub lambda: f64,
    /// Stop once the relative change of the weights `‖wₖ − wₖ₋₁‖ / ‖wₖ₋₁‖` is below this.
    pub tolerance: f64,
    /// Maximum number of re-weighting iterations (≥ 1).
    pub iterations: usize,
}

impl Default for ArplsOptions {
    fn default() -> Self {
        ArplsOptions {
            lambda: 1e6,
            tolerance: 1e-3,
            iterations: 50,
        }
    }
}

/// Asymmetrically reweighted penalized least squares baseline (arPLS, Baek et al. 2015,
/// Analyst 140, 250) of evenly spaced `y`.
///
/// Minimises `Σ wᵢ (yᵢ − zᵢ)² + λ Σ (zᵢ − 2zᵢ₊₁ + zᵢ₊₂)²` like [`als`], but the weights come
/// from the noise: with `m` and `s` the mean and standard deviation of the negative residuals
/// `dᵢ = yᵢ − zᵢ < 0`, `wᵢ = 1 / (1 + exp(2 (dᵢ − (2s − m)) / s))`. Points within the noise
/// keep weight ≈ 1 on both sides, so the baseline runs through the middle of the noise
/// instead of along its lower edge, and points well above it (peaks) get weight ≈ 0, so it
/// does not rise under broad peaks. Non-finite values get weight 0.
pub fn arpls(y: &[f64], opts: &ArplsOptions) -> Result<Vec<f64>, PeakError> {
    let ArplsOptions {
        lambda,
        tolerance,
        iterations,
    } = *opts;
    require(lambda > 0.0 && lambda.is_finite(), || {
        format!("lambda must be positive, got {lambda}")
    })?;
    require(tolerance >= 0.0, || "tolerance must be ≥ 0".into())?;
    require(iterations >= 1, || "iterations must be ≥ 1".into())?;
    let n = y.len();
    let finite = y.iter().filter(|v| v.is_finite()).count();
    if finite < 3 {
        return Err(PeakError::TooFewPoints {
            needed: 3,
            got: finite,
        });
    }
    let (d0, d1, d2) = second_difference_penalty(n, lambda);
    let mut w: Vec<f64> = y
        .iter()
        .map(|v| if v.is_finite() { 1.0 } else { 0.0 })
        .collect();
    let mut z = vec![0.0; n];
    let mut diag = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    for _ in 0..iterations {
        for i in 0..n {
            diag[i] = d0[i] + w[i];
            rhs[i] = if w[i] > 0.0 { w[i] * y[i] } else { 0.0 };
        }
        solve_pentadiagonal(&mut diag, &mut d1.clone(), &d2, &mut rhs, &mut z);
        let neg: Vec<f64> = (0..n)
            .filter(|&i| y[i].is_finite() && y[i] < z[i])
            .map(|i| y[i] - z[i])
            .collect();
        if neg.len() < 2 {
            break;
        }
        let m = neg.iter().sum::<f64>() / neg.len() as f64;
        let sd = (neg.iter().map(|d| (d - m).powi(2)).sum::<f64>() / (neg.len() - 1) as f64).sqrt();
        if sd.is_nan() || sd <= 0.0 {
            break;
        }
        let (mut change, mut norm) = (0.0, 0.0);
        for i in 0..n {
            if !y[i].is_finite() {
                continue;
            }
            let arg = (2.0 * (y[i] - z[i] - (2.0 * sd - m)) / sd).min(700.0);
            let new = 1.0 / (1.0 + arg.exp());
            change += (new - w[i]).powi(2);
            norm += w[i].powi(2);
            w[i] = new;
        }
        if change.sqrt() <= tolerance * norm.sqrt() {
            break;
        }
    }
    Ok(z)
}

/// The main diagonal and the two upper off-diagonals of `λDᵀD` for second differences of
/// `n` points.
fn second_difference_penalty(n: usize, lambda: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut d0 = vec![0.0; n];
    let mut d1 = vec![0.0; n];
    let mut d2 = vec![0.0; n];
    for r in 0..n.saturating_sub(2) {
        d0[r] += lambda;
        d0[r + 1] += 4.0 * lambda;
        d0[r + 2] += lambda;
        d1[r] -= 2.0 * lambda;
        d1[r + 1] -= 2.0 * lambda;
        d2[r] += lambda;
    }
    (d0, d1, d2)
}

/// Solves `A z = r` for a symmetric positive definite pentadiagonal `A` given by its main
/// diagonal `a` and upper off-diagonals `b` (`A[i][i+1]`) and `c` (`A[i][i+2]`).
///
/// Factorises `A = L D Lᵀ` with unit lower `L` (`e = L[i+1][i]`, `f = L[i+2][i]`) in place:
/// `a` becomes `D`, `b` becomes `e`; `r` is overwritten.
fn solve_pentadiagonal(a: &mut [f64], b: &mut [f64], c: &[f64], r: &mut [f64], z: &mut [f64]) {
    let n = a.len();
    let mut f = vec![0.0; n];
    for i in 0..n {
        if i >= 1 {
            a[i] -= b[i - 1] * b[i - 1] * a[i - 1];
        }
        if i >= 2 {
            a[i] -= f[i - 2] * f[i - 2] * a[i - 2];
        }
        if i + 1 < n {
            let mut bi = b[i];
            if i >= 1 {
                bi -= f[i - 1] * b[i - 1] * a[i - 1];
            }
            b[i] = bi / a[i];
        }
        if i + 2 < n {
            f[i] = c[i] / a[i];
        }
    }
    // L u = r, then v = D⁻¹ u, then Lᵀ z = v.
    for i in 0..n {
        if i >= 1 {
            r[i] -= b[i - 1] * r[i - 1];
        }
        if i >= 2 {
            r[i] -= f[i - 2] * r[i - 2];
        }
    }
    for i in (0..n).rev() {
        let mut v = r[i] / a[i];
        if i + 1 < n {
            v -= b[i] * z[i + 1];
        }
        if i + 2 < n {
            v -= f[i] * z[i + 2];
        }
        z[i] = v;
    }
}

/// Parameters of the polynomial baseline with iterative clipping ([`modpoly`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolyBaselineOptions {
    /// Polynomial order (degree), 0–20.
    pub order: usize,
    /// Maximum number of clipping iterations (≥ 1).
    pub iterations: usize,
    /// Stop when the relative change `‖fₖ − fₖ₋₁‖ / ‖fₖ₋₁‖` of the fit falls below this.
    pub tolerance: f64,
}

impl Default for PolyBaselineOptions {
    fn default() -> Self {
        PolyBaselineOptions {
            order: 2,
            iterations: 100,
            tolerance: 1e-3,
        }
    }
}

/// Polynomial baseline with iterative clipping ("ModPoly", Lieber & Mahadevan-Jansen
/// 2003).
///
/// Fits a least-squares polynomial of `order` to the data, replaces every value above the
/// fit by the fit, and repeats until the fit changes by less than `tolerance` (relative)
/// or `iterations` are done. Points with non-finite x or y are not fitted; the baseline
/// is evaluated at every finite x.
pub fn modpoly(x: &[f64], y: &[f64], opts: &PolyBaselineOptions) -> Result<Vec<f64>, PeakError> {
    check_lengths(x, y)?;
    let PolyBaselineOptions {
        order,
        iterations,
        tolerance,
    } = *opts;
    require(order <= 20, || format!("order must be 0–20, got {order}"))?;
    require(iterations >= 1, || "iterations must be ≥ 1".into())?;
    require(tolerance >= 0.0, || {
        format!("tolerance must be ≥ 0, got {tolerance}")
    })?;
    let (px, mut work): (Vec<f64>, Vec<f64>) = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b))
        .unzip();
    let k = order + 1;
    if px.len() < k {
        return Err(PeakError::TooFewPoints {
            needed: k,
            got: px.len(),
        });
    }
    let lo = px.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = px.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mid = 0.5 * (lo + hi);
    let half = if hi > lo { 0.5 * (hi - lo) } else { 1.0 };
    let ts: Vec<f64> = px.iter().map(|&v| (v - mid) / half).collect();
    let (q, r) = qr_vandermonde(&ts, k).ok_or_else(|| {
        PeakError::InvalidParameter(format!(
            "the x values do not determine a polynomial of order {order}"
        ))
    })?;
    let mut qty = vec![0.0; k];
    let mut fit = vec![0.0; px.len()];
    let mut prev: Option<Vec<f64>> = None;
    for _ in 0..iterations {
        for (c, qj) in qty.iter_mut().zip(&q) {
            *c = qj.iter().zip(&work).map(|(a, b)| a * b).sum();
        }
        for (i, f) in fit.iter_mut().enumerate() {
            *f = q.iter().zip(&qty).map(|(qj, c)| qj[i] * c).sum();
        }
        for (wv, &f) in work.iter_mut().zip(&fit) {
            *wv = wv.min(f);
        }
        if let Some(prev) = &prev {
            let diff = fit
                .iter()
                .zip(prev)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt();
            let norm = prev.iter().map(|a| a * a).sum::<f64>().sqrt();
            if diff <= tolerance * norm {
                break;
            }
        }
        prev = Some(fit.clone());
    }
    // Coefficients in t: R c = Qᵀ y by back substitution.
    let mut coef = vec![0.0; k];
    for j in (0..k).rev() {
        let s: f64 = (j + 1..k).map(|i| r[j * k + i] * coef[i]).sum();
        coef[j] = (qty[j] - s) / r[j * k + j];
    }
    Ok(x.iter()
        .map(|&v| {
            if !v.is_finite() {
                return f64::NAN;
            }
            let t = (v - mid) / half;
            coef.iter().rev().fold(0.0, |acc, &c| acc * t + c)
        })
        .collect())
}

/// Thin QR of the Vandermonde matrix `[tⁱʲ]` (k columns) by modified Gram–Schmidt with one
/// reorthogonalisation: the orthonormal columns of `Q` and the upper triangular `R`
/// (row-major `k × k`). `None` if the columns are linearly dependent.
fn qr_vandermonde(ts: &[f64], k: usize) -> Option<(Vec<Vec<f64>>, Vec<f64>)> {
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
    Some((q, r))
}

/// Rubber-band baseline: the lower convex hull of the data, interpolated linearly.
///
/// With `segments > 1` the points are split into that many parts with equally many points
/// (neighbouring parts share their boundary point) and the hull is taken in each part, so
/// the baseline can follow concave backgrounds; each part should be wider than the widest
/// peak. `segments = 1` is the classic rubber band. Points with non-finite x or y are
/// ignored; at equal x the lowest y counts.
pub fn rubber_band(x: &[f64], y: &[f64], segments: usize) -> Result<Vec<f64>, PeakError> {
    require(segments >= 1, || "number of segments must be ≥ 1".into())?;
    let mut pts = sorted_points(x, y)?;
    // Keep the lowest point at each x (stable sort keeps x ascending).
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    pts.dedup_by(|b, a| a.0 == b.0);
    let m = pts.len();
    if m == 0 {
        return Err(PeakError::TooFewPoints { needed: 1, got: 0 });
    }
    let segs = segments.min(m.saturating_sub(1)).max(1);
    let mut hull: Vec<(f64, f64)> = Vec::new();
    for k in 0..segs {
        let (from, to) = (k * (m - 1) / segs, (k + 1) * (m - 1) / segs);
        let part = lower_hull(&pts[from..=to]);
        let skip = usize::from(!hull.is_empty());
        hull.extend_from_slice(&part[skip..]);
    }
    let curve = Curve::new(&hull, false);
    Ok(x.iter().map(|&v| curve.eval(v)).collect())
}

/// Lower convex hull (Andrew's monotone chain) of points with ascending distinct x; always
/// contains the first and last point.
fn lower_hull(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut h: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for &p in pts {
        while h.len() >= 2 {
            let (o, a) = (h[h.len() - 2], h[h.len() - 1]);
            let cross = (a.0 - o.0) * (p.1 - o.1) - (a.1 - o.1) * (p.0 - o.0);
            if cross > 0.0 {
                break;
            }
            h.pop();
        }
        h.push(p);
    }
    h
}

/// `y − baseline`, element by element.
pub fn subtract(y: &[f64], baseline: &[f64]) -> Result<Vec<f64>, PeakError> {
    check_lengths(y, baseline)?;
    Ok(y.iter().zip(baseline).map(|(a, b)| a - b).collect())
}

#[cfg(test)]
mod tests {
    use super::super::testdata::{grid, noise, peaks};
    use super::*;

    fn max_err(a: &[f64], b: &[f64]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max)
    }

    fn line(x: &[f64]) -> Vec<f64> {
        x.iter().map(|&v| 1.0 + 0.002 * v).collect()
    }

    /// Linear baseline + four Gaussians + noise of amplitude `amp`.
    fn signal(x: &[f64], amp: f64) -> Vec<f64> {
        let n = noise(x.len(), amp, 7);
        x.iter()
            .zip(line(x))
            .zip(n)
            .map(|((&v, b), e)| b + peaks(v) + e)
            .collect()
    }

    #[test]
    fn user_anchors_recover_linear_baseline() {
        let x = grid();
        let y = signal(&x, 0.0);
        let anchors = anchors_at(&x, &y, &[50.0, 350.0, 600.0, 760.0, 980.0]).unwrap();
        for interp in [Interpolation::Linear, Interpolation::Spline] {
            let b = anchor_baseline(&x, &anchors, interp).unwrap();
            // Peak tails at the anchors are below 2e-4.
            assert!(max_err(&b, &line(&x)) < 1e-3, "{interp:?}");
        }
    }

    #[test]
    fn anchors_at_with_repeated_x() {
        // A repeated last x made the end segment zero wide: 2 + 0·∞ = NaN.
        let a = anchors_at(
            &[0.0, 1.0, 2.0, 2.0],
            &[0.0, 1.0, 2.0, 3.0],
            &[2.0, 5.0, 1.5],
        )
        .unwrap();
        assert_eq!(a, vec![(2.0, 2.5), (5.0, 2.5), (1.5, 1.75)]);
        assert_eq!(
            anchors_at(&[1.0, 1.0], &[2.0, 4.0], &[0.0]).unwrap(),
            vec![(0.0, 3.0)]
        );
    }

    #[test]
    fn anchors_at_interpolates_and_clamps() {
        let x = [0.0, 1.0, 2.0];
        let y = [0.0, 10.0, 20.0];
        assert_eq!(
            anchors_at(&x, &y, &[0.25, -5.0, 9.0]).unwrap(),
            vec![(0.25, 2.5), (-5.0, 0.0), (9.0, 20.0)]
        );
        // Descending x reads the same data.
        let xr = [2.0, 1.0, 0.0];
        let yr = [20.0, 10.0, 0.0];
        assert_eq!(anchors_at(&xr, &yr, &[1.5]).unwrap(), vec![(1.5, 15.0)]);
        assert_eq!(
            anchors_at(&[0.0, 2.0, 1.0], &y, &[1.0]),
            Err(PeakError::NotMonotonic)
        );
    }

    #[test]
    fn natural_spline_reference() {
        // Natural cubic spline through (0,0), (1,1), (2,0): M₁ = −3, so
        // S(0.5) = 0.5 + (0.125 − 0.5)·(−3)/6 = 0.6875 (scipy.interpolate.CubicSpline(
        // [0, 1, 2], [0, 1, 0], bc_type="natural")(0.5) gives the same). Outside, the end
        // slopes ±1.5 continue linearly (unlike SciPy, which extrapolates the cubic).
        let anchors = [(2.0, 0.0), (0.0, 0.0), (1.0, 1.0)];
        let b =
            anchor_baseline(&[0.5, 1.5, 1.0, -1.0, 3.0], &anchors, Interpolation::Spline).unwrap();
        let want = [0.6875, 0.6875, 1.0, -1.5, -1.5];
        assert!(max_err(&b, &want) < 1e-12, "{b:?}");
        let lin = anchor_baseline(&[0.5, -1.0, 3.0], &anchors, Interpolation::Linear).unwrap();
        assert!(max_err(&lin, &[0.5, -1.0, -1.0]) < 1e-12, "{lin:?}");
        // One anchor: constant; NaN x: NaN.
        let c = anchor_baseline(&[0.0, f64::NAN], &[(1.0, 4.0)], Interpolation::Spline).unwrap();
        assert_eq!(c[0], 4.0);
        assert!(c[1].is_nan());
        assert!(anchor_baseline(&[0.0], &[], Interpolation::Linear).is_err());
    }

    #[test]
    fn auto_anchors_recover_linear_baseline() {
        let x = grid();
        let y = signal(&x, 0.02);
        let anchors = auto_anchors(&x, &y, 5, 11).unwrap();
        assert_eq!(anchors.len(), 5);
        let b = anchor_baseline(&x, &anchors, Interpolation::Linear).unwrap();
        let err = max_err(&b, &line(&x));
        assert!(err < 0.05, "{err}");
        // Few candidates: all of them are returned.
        let a = auto_anchors(&[0.0, 1.0, 2.0, 3.0], &[1.0, 0.0, 1.0, 2.0], 3, 1).unwrap();
        assert_eq!(a, vec![(1.0, 0.0)]);
        assert!(auto_anchors(&x, &y, 5, 4).is_err());
    }

    #[test]
    fn als_recovers_linear_baseline() {
        let x = grid();
        let mut y = signal(&x, 0.02);
        let opts = AlsOptions {
            lambda: 1e7,
            p: 0.001,
            iterations: 20,
        };
        let b = als(&y, &opts).unwrap();
        let err = max_err(&b, &line(&x));
        assert!(err < 0.1, "{err}");
        // Missing values are bridged.
        y[1000] = f64::NAN;
        y[1001] = f64::INFINITY;
        let b = als(&y, &opts).unwrap();
        assert!(b.iter().all(|v| v.is_finite()));
        assert!(max_err(&b, &line(&x)) < 0.1);
    }

    #[test]
    fn als_reproduces_a_line_exactly_and_validates() {
        // A straight line has no second differences, so with any weights z = y.
        let y: Vec<f64> = (0..50).map(|i| 3.0 - 0.5 * f64::from(i)).collect();
        let b = als(&y, &AlsOptions::default()).unwrap();
        assert!(max_err(&b, &y) < 1e-6);
        assert_eq!(
            als(&[1.0, 2.0], &AlsOptions::default()).unwrap(),
            [1.0, 2.0]
        );
        assert!(als(&[1.0, f64::NAN, f64::NAN], &AlsOptions::default()).is_err());
        let bad = AlsOptions {
            p: 1.0,
            ..AlsOptions::default()
        };
        assert!(als(&y, &bad).is_err());
    }

    /// Noisy spectrum: line 50 + 0.02 x over 400–1800 (2000 points), Gaussian peaks
    /// (centre, height, σ) and noise of SD 10 (sum of 12 uniforms, deterministic).
    fn noisy_spectrum() -> (Vec<f64>, Vec<f64>) {
        let n = 2000;
        let x: Vec<f64> = (0..n)
            .map(|i| 400.0 + 1400.0 * i as f64 / (n - 1) as f64)
            .collect();
        let mut seed = 42u64;
        let mut noise = || {
            let mut s = 0.0;
            for _ in 0..12 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s += seed as f64 / u64::MAX as f64;
            }
            s - 6.0
        };
        let peaks = [
            (620.0, 400.0, 12.0),
            (1005.0, 250.0, 8.0),
            (1350.0, 600.0, 20.0),
            (1580.0, 320.0, 15.0),
        ];
        let y = x
            .iter()
            .map(|&v| {
                let p: f64 = peaks
                    .iter()
                    .map(|&(c, h, s): &(f64, f64, f64)| h * (-0.5 * ((v - c) / s).powi(2)).exp())
                    .sum();
                50.0 + 0.02 * v + p + 10.0 * noise()
            })
            .collect();
        (x, y)
    }

    #[test]
    fn arpls_follows_the_middle_of_the_noise_and_not_the_peaks() {
        // Issue #7: ALS hugs the lower edge of the noise (about −2 σ) and, at λ = 10⁶, rises
        // under the broad peak at 1350; arPLS stays within 0.6 σ of the true baseline.
        let (x, y) = noisy_spectrum();
        let truth: Vec<f64> = x.iter().map(|v| 50.0 + 0.02 * v).collect();
        let opts = ArplsOptions {
            lambda: 1.6e7,
            ..ArplsOptions::default()
        };
        let b = arpls(&y, &opts).unwrap();
        let err = max_err(&b, &truth);
        assert!(err < 6.0, "arPLS max deviation {err}");
        let als_b = als(
            &y,
            &AlsOptions {
                lambda: 1e6,
                ..AlsOptions::default()
            },
        )
        .unwrap();
        assert!(
            max_err(&als_b, &truth) > 15.0,
            "ALS should be off (reference)"
        );
        // A straight line is reproduced; missing values are bridged; bad options fail.
        let line: Vec<f64> = (0..50).map(|i| 3.0 - 0.5 * f64::from(i)).collect();
        assert!(max_err(&arpls(&line, &ArplsOptions::default()).unwrap(), &line) < 1e-6);
        let mut gap = y.clone();
        gap[100] = f64::NAN;
        assert!(arpls(&gap, &opts).unwrap().iter().all(|v| v.is_finite()));
        assert!(arpls(&[1.0, 2.0], &opts).is_err());
        let bad = ArplsOptions {
            lambda: 0.0,
            ..ArplsOptions::default()
        };
        assert!(arpls(&y, &bad).is_err());
    }

    #[test]
    fn pentadiagonal_solver_matches_dense_solution() {
        // A = tridiag-like SPD matrix; check A z = r by multiplication.
        let n = 7;
        let a: Vec<f64> = (0..n).map(|i| 10.0 + i as f64).collect();
        let b: Vec<f64> = (0..n).map(|i| -1.0 - 0.1 * i as f64).collect();
        let c: Vec<f64> = (0..n).map(|i| 0.5 + 0.05 * i as f64).collect();
        let r: Vec<f64> = (0..n).map(|i| (i as f64).sin()).collect();
        let mut z = vec![0.0; n];
        solve_pentadiagonal(&mut a.clone(), &mut b.clone(), &c, &mut r.clone(), &mut z);
        for i in 0..n {
            let mut s = a[i] * z[i];
            if i + 1 < n {
                s += b[i] * z[i + 1];
            }
            if i + 2 < n {
                s += c[i] * z[i + 2];
            }
            if i >= 1 {
                s += b[i - 1] * z[i - 1];
            }
            if i >= 2 {
                s += c[i - 2] * z[i - 2];
            }
            assert!((s - r[i]).abs() < 1e-12, "row {i}");
        }
    }

    #[test]
    #[ignore = "timing, run in release mode"]
    fn als_is_fast() {
        let n = 100_000;
        let x: Vec<f64> = (0..n).map(f64::from).collect();
        let e = noise(n as usize, 0.02, 3);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&v, &e)| 1.0 + 1e-5 * v + 5.0 * (-((v - 40_000.0) / 300.0).powi(2)).exp() + e)
            .collect();
        let start = std::time::Instant::now();
        let b = als(
            &y,
            &AlsOptions {
                lambda: 1e9,
                p: 0.01,
                iterations: 10,
            },
        )
        .unwrap();
        let took = start.elapsed();
        assert_eq!(b.len(), y.len());
        assert!(took.as_millis() < 200, "{took:?}");
    }

    #[test]
    fn modpoly_recovers_quadratic_baseline() {
        let x = grid();
        let base: Vec<f64> = x.iter().map(|&v| 1.0 + 0.004 * v - 3e-6 * v * v).collect();
        let e = noise(x.len(), 0.02, 11);
        let y: Vec<f64> = x
            .iter()
            .zip(&base)
            .zip(&e)
            .map(|((&v, b), e)| b + peaks(v) + e)
            .collect();
        let opts = PolyBaselineOptions {
            order: 2,
            iterations: 200,
            tolerance: 1e-6,
        };
        let b = modpoly(&x, &y, &opts).unwrap();
        let err = max_err(&b, &base);
        assert!(err < 0.06, "{err}");
        // Order 0 on a constant is the constant; too few points is an error.
        let c = modpoly(
            &[0.0, 1.0, f64::NAN],
            &[2.0, 2.0, 5.0],
            &PolyBaselineOptions { order: 0, ..opts },
        )
        .unwrap();
        assert!((c[0] - 2.0).abs() < 1e-12 && (c[1] - 2.0).abs() < 1e-12 && c[2].is_nan());
        assert_eq!(
            modpoly(&[0.0, 1.0], &[1.0, 2.0], &opts),
            Err(PeakError::TooFewPoints { needed: 3, got: 2 })
        );
    }

    #[test]
    fn modpoly_single_pass_is_least_squares() {
        // Least-squares line through (0,0), (1,1), (2,3): slope 1.5, intercept −1/6
        // (numpy.polyfit([0, 1, 2], [0, 1, 3], 1) gives [1.5, -0.16666667]).
        let opts = PolyBaselineOptions {
            order: 1,
            iterations: 1,
            tolerance: 0.0,
        };
        let b = modpoly(&[0.0, 1.0, 2.0], &[0.0, 1.0, 3.0], &opts).unwrap();
        let want = [-1.0 / 6.0, 4.0 / 3.0, 17.0 / 6.0];
        assert!(max_err(&b, &want) < 1e-12, "{b:?}");
    }

    #[test]
    fn rubber_band_linear_and_convex() {
        let x = grid();
        let y = signal(&x, 0.0);
        let b = rubber_band(&x, &y, 1).unwrap();
        assert!(max_err(&b, &line(&x)) < 1e-9);
        // Descending x gives the same baseline, reversed.
        let xr: Vec<f64> = x.iter().rev().copied().collect();
        let yr: Vec<f64> = y.iter().rev().copied().collect();
        let br = rubber_band(&xr, &yr, 1).unwrap();
        assert!(br.iter().rev().zip(&b).all(|(p, q)| (p - q).abs() < 1e-12));
        // Convex background: chords over the peaks deviate by the sagitta only.
        let base: Vec<f64> = x
            .iter()
            .map(|&v| 1.0 + 4e-6 * (v - 500.0).powi(2))
            .collect();
        let y: Vec<f64> = x.iter().zip(&base).map(|(&v, b)| b + peaks(v)).collect();
        let b = rubber_band(&x, &y, 1).unwrap();
        let err = max_err(&b, &base);
        assert!(err < 0.05, "{err}");
    }

    #[test]
    fn rubber_band_segments_follow_concave_background() {
        let x = grid();
        let mut y: Vec<f64> = x
            .iter()
            .map(|&v| 2.0 - 4e-6 * (v - 500.0).powi(2))
            .collect();
        let base = y.clone();
        // One hull is the chord between the ends, 1.0 below the top.
        let b = rubber_band(&x, &y, 1).unwrap();
        assert!((max_err(&b, &base) - 1.0).abs() < 1e-9);
        // Twenty segments: chords over 50 x units sag by 4e-6·50²/4 = 0.0025.
        let b = rubber_band(&x, &y, 20).unwrap();
        let err = max_err(&b, &base);
        assert!(err < 0.0026, "{err}");
        // A missing value is bridged.
        y[333] = f64::NAN;
        let b = rubber_band(&x, &y, 20).unwrap();
        assert!(b[333].is_finite());
        assert!(rubber_band(&x, &y, 0).is_err());
        assert_eq!(rubber_band(&[1.0], &[5.0], 3).unwrap(), [5.0]);
    }

    #[test]
    fn subtract_removes_baseline() {
        assert_eq!(subtract(&[3.0, 4.0], &[1.0, 5.0]).unwrap(), [2.0, -1.0]);
        assert_eq!(
            subtract(&[3.0], &[1.0, 5.0]),
            Err(PeakError::LengthMismatch { x: 1, y: 2 })
        );
    }
}
