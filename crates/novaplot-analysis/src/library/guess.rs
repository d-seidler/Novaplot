//! Building blocks of the automatic initial guesses.
//!
//! All routines work on [`Data`]: the finite points, sorted by x. They are deliberately
//! simple and robust (medians at the edges, moving averages, integrals instead of
//! derivatives, small grid searches with linear least squares for the linear parameters).

use std::borrow::Cow;

/// Largest number of points the grid-search guesses work on; larger data are reduced by
/// [`Data::reduced`] first, so those guesses cost `O(n)` plus a constant instead of growing
/// with `n` times the grid size.
pub(crate) const MAX_GRID_POINTS: usize = 1000;

/// Finite (x, y) points sorted by x.
#[derive(Clone)]
pub(crate) struct Data {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

impl Data {
    /// Drops non-finite points and sorts by x.
    pub fn new(x: &[f64], y: &[f64]) -> Self {
        let mut pts: Vec<(f64, f64)> = x
            .iter()
            .zip(y)
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(&x, &y)| (x, y))
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (x, y) = pts.into_iter().unzip();
        Self { x, y }
    }

    /// The subset with x > 0, mapped through `f` (e.g. `ln`).
    pub fn positive_x(&self, f: impl Fn(f64) -> f64) -> Self {
        let (x, y) = self
            .x
            .iter()
            .zip(&self.y)
            .filter(|(x, _)| **x > 0.0)
            .map(|(&x, &y)| (f(x), y))
            .unzip();
        Self { x, y }
    }

    pub fn len(&self) -> usize {
        self.x.len()
    }

    /// The data unchanged if it has at most `max` points, else `max` points that are the means
    /// of x and y over consecutive runs of (nearly) equal length. Averaging keeps the shape and
    /// lowers the noise; only features narrower than one run are lost.
    pub fn reduced(&self, max: usize) -> Cow<'_, Data> {
        let n = self.len();
        if n <= max || max == 0 {
            return Cow::Borrowed(self);
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let (x, y) = (0..max)
            .map(|k| {
                let (a, b) = (k * n / max, (k + 1) * n / max);
                (mean(&self.x[a..b]), mean(&self.y[a..b]))
            })
            .unzip();
        Cow::Owned(Self { x, y })
    }

    /// x range (max − min), at least a tiny positive number.
    pub fn span(&self) -> f64 {
        match (self.x.first(), self.x.last()) {
            (Some(a), Some(b)) if b > a => b - a,
            _ => 1.0,
        }
    }

    fn edge(&self) -> usize {
        (self.len() / 10).max(1).min(self.len())
    }

    /// Median of y over the first 10 % of the points.
    pub fn left_level(&self) -> f64 {
        median(&self.y[..self.edge()])
    }

    /// Median of y over the last 10 % of the points.
    pub fn right_level(&self) -> f64 {
        median(&self.y[self.len() - self.edge()..])
    }

    /// y smoothed with a short centred moving average.
    pub fn smoothed(&self) -> Vec<f64> {
        let n = self.len();
        let h = (n / 60).min(3);
        (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(h), (i + h + 1).min(n));
                self.y[a..b].iter().sum::<f64>() / (b - a) as f64
            })
            .collect()
    }

    /// Cumulative trapezoidal integral of `v` over x, starting at 0.
    pub fn cumulative(&self, v: &[f64]) -> Vec<f64> {
        let mut s = 0.0;
        let mut out = Vec::with_capacity(v.len());
        for i in 0..v.len() {
            if i > 0 {
                s += 0.5 * (v[i] + v[i - 1]) * (self.x[i] - self.x[i - 1]);
            }
            out.push(s);
        }
        out
    }
}

/// Median (NaN for an empty slice).
pub(crate) fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let m = s.len() / 2;
    if s.len() % 2 == 1 {
        s[m]
    } else {
        0.5 * (s[m - 1] + s[m])
    }
}

/// Linear least squares `y ≈ Σ c_j cols[j]` via column-scaled normal equations. Returns the
/// coefficients and the residual sum of squares, or `None` if singular or not finite.
pub(crate) fn lstsq(cols: &[Vec<f64>], y: &[f64]) -> Option<(Vec<f64>, f64)> {
    let k = cols.len();
    let scale: Vec<f64> = cols
        .iter()
        .map(|c| c.iter().map(|v| v * v).sum::<f64>().sqrt())
        .collect();
    if scale.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
        return None;
    }
    let mut a = vec![0.0; k * (k + 1)];
    for i in 0..k {
        for j in 0..k {
            a[i * (k + 1) + j] = cols[i]
                .iter()
                .zip(&cols[j])
                .map(|(u, v)| u * v)
                .sum::<f64>()
                / (scale[i] * scale[j]);
        }
        a[i * (k + 1) + k] = cols[i].iter().zip(y).map(|(u, v)| u * v).sum::<f64>() / scale[i];
    }
    let c = solve(&mut a, k)?;
    let c: Vec<f64> = c.iter().zip(&scale).map(|(c, s)| c / s).collect();
    let rss = y
        .iter()
        .enumerate()
        .map(|(i, &y)| {
            let f: f64 = cols.iter().zip(&c).map(|(col, c)| c * col[i]).sum();
            (y - f).powi(2)
        })
        .sum::<f64>();
    (c.iter().all(|v| v.is_finite()) && rss.is_finite()).then_some((c, rss))
}

/// Gaussian elimination with partial pivoting on the augmented k × (k+1) matrix.
fn solve(a: &mut [f64], k: usize) -> Option<Vec<f64>> {
    let w = k + 1;
    for col in 0..k {
        let piv =
            (col..k).max_by(|&i, &j| a[i * w + col].abs().total_cmp(&a[j * w + col].abs()))?;
        if a[piv * w + col].abs() < 1e-13 {
            return None;
        }
        for j in 0..w {
            a.swap(col * w + j, piv * w + j);
        }
        for i in col + 1..k {
            let f = a[i * w + col] / a[col * w + col];
            for j in col..w {
                a[i * w + j] -= f * a[col * w + j];
            }
        }
    }
    let mut x = vec![0.0; k];
    for i in (0..k).rev() {
        let s: f64 = (i + 1..k).map(|j| a[i * w + j] * x[j]).sum();
        x[i] = (a[i * w + k] - s) / a[i * w + i];
    }
    Some(x)
}

/// Logarithmically spaced values from `a` to `b` (both > 0).
pub(crate) fn log_grid(a: f64, b: f64, n: usize) -> Vec<f64> {
    let (la, lb) = (a.ln(), b.ln());
    (0..n)
        .map(|i| (la + (lb - la) * i as f64 / (n - 1).max(1) as f64).exp())
        .collect()
}

/// Polynomial coefficients (ascending powers of x) of degree `deg` by least squares in a
/// centred, scaled variable.
pub(crate) fn polyfit(d: &Data, deg: usize) -> Option<Vec<f64>> {
    let m = 0.5 * (d.x[0] + d.x[d.len() - 1]);
    let s = 0.5 * d.span();
    let t: Vec<f64> = d.x.iter().map(|x| (x - m) / s).collect();
    let cols: Vec<Vec<f64>> = (0..=deg)
        .map(|k| t.iter().map(|t| t.powi(k as i32)).collect())
        .collect();
    let (c, _) = lstsq(&cols, &d.y)?;
    // Σ c_k ((x − m)/s)^k expanded into powers of x.
    let mut out = vec![0.0; deg + 1];
    for (k, ck) in c.iter().enumerate() {
        let mut binom = 1.0;
        for (j, o) in out.iter_mut().enumerate().take(k + 1) {
            // term C(k, j) x^j (−m)^(k−j) / s^k
            *o += ck * binom * (-m).powi((k - j) as i32) / s.powi(k as i32);
            binom = binom * (k - j) as f64 / (j + 1) as f64;
        }
    }
    Some(out)
}

/// A peak above a baseline.
pub(crate) struct Peak {
    /// Baseline from the edges.
    pub y0: f64,
    /// Position of the largest deviation from the baseline.
    pub xc: f64,
    /// Signed height above the baseline.
    pub h: f64,
    /// Full width at half maximum.
    pub fwhm: f64,
    /// Half-maximum crossing left and right of the centre, if found.
    pub left: Option<f64>,
    pub right: Option<f64>,
}

/// Finds the dominant peak (or dip).
pub(crate) fn peak(d: &Data) -> Peak {
    if d.len() < 3 {
        return Peak {
            y0: 0.0,
            xc: d.x.first().copied().unwrap_or(0.0),
            h: d.y.first().copied().unwrap_or(1.0),
            fwhm: 1.0,
            left: None,
            right: None,
        };
    }
    let y0 = 0.5 * (d.left_level() + d.right_level());
    let s: Vec<f64> = d.smoothed().iter().map(|v| v - y0).collect();
    let i = (0..s.len())
        .max_by(|&a, &b| s[a].abs().total_cmp(&s[b].abs()))
        .unwrap_or(0);
    let h = s[i];
    let half = h.abs() / 2.0;
    let sg = h.signum();
    let cross = |j: usize, k: usize| {
        // s crosses the half level between j (above) and k (below).
        let (a, b) = (sg * s[j] - half, sg * s[k] - half);
        d.x[j] + (d.x[k] - d.x[j]) * a / (a - b)
    };
    let left = (0..i)
        .rev()
        .find(|&k| sg * s[k] <= half)
        .map(|k| cross(k + 1, k));
    let right = (i + 1..s.len())
        .find(|&k| sg * s[k] <= half)
        .map(|k| cross(k - 1, k));
    let xc = d.x[i];
    let min_width = d.span() / d.len() as f64;
    let fwhm = match (left, right) {
        (Some(l), Some(r)) => r - l,
        (Some(l), None) => 2.0 * (xc - l),
        (None, Some(r)) => 2.0 * (r - xc),
        (None, None) => d.span() / 4.0,
    }
    .max(min_width);
    Peak {
        y0,
        xc,
        h,
        fwhm,
        left,
        right,
    }
}

/// A step from a left plateau `a1` to a right plateau `a2`, approximated as a logistic
/// `a2 + (a1 − a2)/(1 + exp((x − x0)/dx))`, and the first two moments of the step treated as
/// a distribution function.
pub(crate) struct Step {
    pub a1: f64,
    pub a2: f64,
    /// Mean of the step position.
    pub mean: f64,
    /// Standard deviation of the step position.
    pub sd: f64,
}

/// Plateaus from the edges, centre and width from the moments of
/// `F = (y − a1)/(a2 − a1)` (integrals, so noise averages out).
pub(crate) fn step(d: &Data) -> Step {
    let (a1, a2) = (d.left_level(), d.right_level());
    let span = d.span();
    let fallback = Step {
        a1,
        a2,
        mean: d.x.first().map_or(0.0, |x| x + span / 2.0),
        sd: span / 6.0,
    };
    if d.len() < 3 || a1 == a2 {
        return fallback;
    }
    let x0 = d.x[0];
    let u: Vec<f64> = d.x.iter().map(|x| x - x0).collect();
    let f: Vec<f64> = d.y.iter().map(|y| (y - a1) / (a2 - a1)).collect();
    let uf: Vec<f64> = u.iter().zip(&f).map(|(u, f)| u * f).collect();
    let i1 = *d.cumulative(&f).last().unwrap_or(&0.0);
    let i2 = *d.cumulative(&uf).last().unwrap_or(&0.0);
    // For F from 0 to 1 on [0, U]: E[u] = U − ∫F, E[u²] = U² − 2∫uF.
    let mean = span - i1;
    let var = span * span - 2.0 * i2 - mean * mean;
    if !(mean.is_finite() && var > 0.0) {
        return fallback;
    }
    Step {
        a1,
        a2,
        mean: x0 + mean.clamp(0.0, span),
        sd: var.sqrt().clamp(span * 1e-3, span),
    }
}

/// `y ≈ c + Σ a_k exp(s·u/t_k)` with `u = x − x[0]` and `k = n_terms` time constants from a
/// logarithmic grid (variable projection). Returns `(c, [(a_k, t_k)])` with t ascending, the
/// amplitudes referred to u (not x).
pub(crate) fn exp_grid(d: &Data, n_terms: usize, s: f64) -> Option<(f64, Vec<(f64, f64)>)> {
    let d = d.reduced(MAX_GRID_POINTS);
    let d = &*d;
    let span = d.span();
    let x0 = *d.x.first()?;
    let u: Vec<f64> = d.x.iter().map(|x| x - x0).collect();
    let lo = if s > 0.0 { span / 40.0 } else { span / 200.0 };
    let grid = log_grid(lo, span * 10.0, if n_terms >= 3 { 18 } else { 36 });
    let column = |t: f64| -> Vec<f64> { u.iter().map(|u| (s * u / t).exp()).collect() };
    let basis: Vec<Vec<f64>> = grid.iter().map(|&t| column(t)).collect();
    let ones = vec![1.0; u.len()];
    let solve = |cols: Vec<Vec<f64>>| {
        let mut all = vec![ones.clone()];
        all.extend(cols);
        lstsq(&all, &d.y)
    };
    let mut best: Option<(f64, Vec<usize>)> = None;
    let mut idx: Vec<usize> = (0..n_terms).collect();
    loop {
        if let Some((_, rss)) = solve(idx.iter().map(|&i| basis[i].clone()).collect())
            && best.as_ref().is_none_or(|b| rss < b.0)
        {
            best = Some((rss, idx.clone()));
        }
        // Next strictly increasing index combination.
        let mut k = n_terms;
        loop {
            if k == 0 {
                // Refine each time constant between its grid neighbours (golden section on
                // ln t), a few sweeps.
                let (_, idx) = best?;
                let ratio = (grid[1] / grid[0]).ln();
                let mut lt: Vec<f64> = idx.iter().map(|&i| grid[i].ln()).collect();
                let rss = |lt: &[f64]| {
                    solve(lt.iter().map(|l| column(l.exp())).collect())
                        .map_or(f64::INFINITY, |r| r.1)
                };
                for _ in 0..3 {
                    for k in 0..n_terms {
                        let (mut a, mut b) = (lt[k] - ratio, lt[k] + ratio);
                        let g = 0.618_033_988_749_895;
                        let mut trial = lt.clone();
                        for _ in 0..20 {
                            let (c, e) = (b - g * (b - a), a + g * (b - a));
                            trial[k] = c;
                            let fc = rss(&trial);
                            trial[k] = e;
                            if fc < rss(&trial) {
                                b = e;
                            } else {
                                a = c;
                            }
                        }
                        trial[k] = 0.5 * (a + b);
                        if rss(&trial) < rss(&lt) {
                            lt = trial;
                        }
                    }
                }
                let ts: Vec<f64> = lt.iter().map(|l| l.exp()).collect();
                let (c, _) = solve(ts.iter().map(|&t| column(t)).collect())?;
                let mut terms: Vec<(f64, f64)> = c[1..].iter().copied().zip(ts).collect();
                terms.sort_by(|a, b| a.1.total_cmp(&b.1));
                return Some((c[0], terms));
            }
            k -= 1;
            if idx[k] < grid.len() - n_terms + k {
                idx[k] += 1;
                for j in k + 1..n_terms {
                    idx[j] = idx[j - 1] + 1;
                }
                break;
            }
        }
    }
}

/// Single exponential `y ≈ c + a·exp(λ·u)`, `u = x − x[0]`, by the integral method:
/// `y = y(0) + λ·∫y du − λ·c·u` is linear in (y(0), λ, λc). Returns `(c, a, λ)`.
pub(crate) fn exp_integral(d: &Data) -> Option<(f64, f64, f64)> {
    if d.len() < 4 {
        return None;
    }
    let x0 = d.x[0];
    let u: Vec<f64> = d.x.iter().map(|x| x - x0).collect();
    let s = d.cumulative(&d.y);
    let (c, _) = lstsq(&[vec![1.0; u.len()], s, u.clone()], &d.y)?;
    let lambda = c[1];
    if !(lambda.is_finite() && lambda != 0.0 && (lambda * d.span()).abs() < 700.0) {
        return None;
    }
    let e: Vec<f64> = u.iter().map(|u| (lambda * u).exp()).collect();
    let (c, _) = lstsq(&[vec![1.0; u.len()], e], &d.y)?;
    Some((c[0], c[1], lambda))
}

/// Cycles over the x range below which [`sine`] scans the frequency directly instead of
/// trusting the periodogram, which cannot resolve a peak that close to zero frequency.
const LOW_CYCLES: f64 = 3.0;

/// Points per cycle of the dominant frequency that the data keep when [`sine`] (and the
/// damped-sine guess) average them down for the least-squares refinement: averaging over an
/// eighth of a period lowers the amplitude by less than 3 % and does not alias.
pub(crate) const POINTS_PER_CYCLE: f64 = 8.0;

/// The data averaged down to at least [`MAX_GRID_POINTS`] and at least
/// [`POINTS_PER_CYCLE`] points per period of angular frequency `w`.
pub(crate) fn reduced_for_frequency(d: &Data, w: f64) -> Cow<'_, Data> {
    let cycles = w * d.span() / (2.0 * std::f64::consts::PI);
    let points = (POINTS_PER_CYCLE * cycles).min(d.len() as f64);
    d.reduced((points.max(0.0) as usize).max(MAX_GRID_POINTS))
}

/// Minimum of `f` on `[a, b]` by golden-section search (`iters` evaluations after the first
/// two); assumes `f` is unimodal there.
fn golden(mut f: impl FnMut(f64) -> f64, mut a: f64, mut b: f64, iters: usize) -> f64 {
    let g = 0.618_033_988_749_895;
    let (mut c, mut e) = (b - g * (b - a), a + g * (b - a));
    let (mut fc, mut fe) = (f(c), f(e));
    for _ in 0..iters {
        if fc < fe {
            (b, e, fe) = (e, c, fc);
            c = b - g * (b - a);
            fc = f(c);
        } else {
            (a, c, fc) = (c, e, fe);
            e = a + g * (b - a);
            fe = f(e);
        }
    }
    0.5 * (a + b)
}

/// Cycles over the x range of the strongest periodic component between `lo` and `hi` cycles:
/// the peak of the periodogram of the data on a uniform grid (points averaged into the nearest
/// grid node, empty nodes interpolated linearly, so non-uniform x works too), zero-padded
/// fourfold and interpolated parabolically between bins. `O(n + M log M)` with at most 2¹⁶
/// grid nodes.
fn periodogram_peak(d: &Data, lo: f64, hi: f64) -> Option<f64> {
    let n = d.len();
    let (x0, span) = (d.x[0], d.x[n - 1] - d.x[0]);
    let m = (4 * n).next_power_of_two().clamp(256, 1 << 16);
    let mut sum = vec![0.0; m];
    let mut count = vec![0u32; m];
    let scale = (m - 1) as f64 / span;
    for (&x, &y) in d.x.iter().zip(&d.y) {
        let k = (((x - x0) * scale).round() as usize).min(m - 1);
        sum[k] += y;
        count[k] += 1;
    }
    // Nodes 0 and m − 1 hold the first and last point.
    let mut last = 0;
    for k in 0..m {
        if count[k] == 0 {
            continue;
        }
        sum[k] /= f64::from(count[k]);
        for j in last + 1..k {
            let t = (j - last) as f64 / (k - last) as f64;
            sum[j] = sum[last] + t * (sum[k] - sum[last]);
        }
        last = k;
    }
    let mean = sum.iter().sum::<f64>() / m as f64;
    let pad = 4;
    let mut g = vec![0.0; pad * m];
    for (g, s) in g.iter_mut().zip(&sum) {
        *g = s - mean;
    }
    let power: Vec<f64> = crate::signal::rfft(&g)
        .iter()
        .map(|c| c.norm_sqr())
        .collect();
    // Bin k is k (m − 1) / (pad m) cycles over the range.
    let per_bin = (m - 1) as f64 / (pad * m) as f64;
    let k_lo = ((lo / per_bin).ceil() as usize).max(1);
    let k_hi = ((hi / per_bin).floor() as usize).min(power.len() - 2);
    let k = (k_lo..=k_hi).max_by(|&a, &b| power[a].total_cmp(&power[b]))?;
    if power[k].is_nan() || power[k] <= 0.0 {
        return None;
    }
    // Parabola through the logarithms of the three bins around the peak.
    let (pa, pb, pc) = (power[k - 1].ln(), power[k].ln(), power[k + 1].ln());
    let den = pa - 2.0 * pb + pc;
    let shift = if den < 0.0 && den.is_finite() {
        (0.5 * (pa - pc) / den).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Some((k as f64 + shift) * per_bin)
}

fn harmonic_columns(d: &Data, frequencies: &[f64]) -> Vec<Vec<f64>> {
    frequencies
        .iter()
        .flat_map(|&w| {
            let (c, s): (Vec<_>, Vec<_>) =
                d.x.iter()
                    .map(|x| {
                        let (s, c) = (w * (x - d.x[0])).sin_cos();
                        (c, s)
                    })
                    .unzip();
            [c, s]
        })
        .collect()
}

fn angular_peak(d: &Data) -> Option<f64> {
    let cycles = periodogram_peak(d, 0.75, d.len() as f64 / 2.0)?;
    Some(cycles * std::f64::consts::TAU / d.span())
}

pub(super) fn fourier(d: &Data, terms: usize) -> Vec<f64> {
    let bin = std::f64::consts::TAU / d.span();
    let dominant = angular_peak(d).unwrap_or(bin);
    let d = reduced_for_frequency(d, dominant * terms as f64);
    let solve = |w: f64| {
        let frequencies: Vec<_> = (1..=terms).map(|k| k as f64 * w).collect();
        let mut cols = vec![vec![1.0; d.len()]];
        cols.extend(harmonic_columns(&d, &frequencies));
        lstsq(&cols, &d.y)
    };
    let mut best = None;
    for k in 1..=terms {
        let w = dominant / k as f64;
        let width = 0.45 * bin / k as f64;
        let w = golden(
            |w| solve(w).map_or(f64::INFINITY, |s| s.1),
            (w - width).max(0.1 * bin),
            w + width,
            20,
        );
        if let Some((c, rss)) = solve(w)
            && best
                .as_ref()
                .is_none_or(|(_, _, best_rss)| rss < best_rss * (1.0 - 1e-8))
        {
            best = Some((w, c, rss));
        }
    }
    let Some((w, mut c, _)) = best else {
        let mut c = vec![0.0; 2 * terms + 2];
        c[0] = median(&d.y);
        c[1] = 1.0;
        c[2 * terms + 1] = dominant;
        return c;
    };
    for (k, pair) in c[1..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let (s, cos) = ((k + 1) as f64 * w * d.x[0]).sin_cos();
        (pair[0], pair[1]) = (pair[0] * cos - pair[1] * s, pair[0] * s + pair[1] * cos);
    }
    c.push(w);
    c
}

pub(super) fn sines(d: &Data, terms: usize) -> Vec<f64> {
    let bin = std::f64::consts::TAU / d.span();
    let d = &*d.reduced(4096);
    let mut residual = d.clone();
    let mut frequencies: Vec<f64> = Vec::with_capacity(terms);
    let solve = |w: &[f64]| lstsq(&harmonic_columns(d, w), &d.y);
    for _ in 0..terms {
        let fallback = (1..)
            .map(|k| k as f64 * bin)
            .find(|f| frequencies.iter().all(|w| (w - f).abs() > 0.5 * bin))
            .unwrap_or(bin);
        let w = angular_peak(&residual)
            .filter(|f| frequencies.iter().all(|w| (w - f).abs() > 0.5 * bin))
            .unwrap_or(fallback);
        frequencies.push(w);
        // Refine after each peak so leakage from the strongest term does not hide weaker ones.
        refine_frequencies(&mut frequencies, bin, &solve);
        if let Some((c, _)) = solve(&frequencies) {
            let cols = harmonic_columns(d, &frequencies);
            for (i, y) in residual.y.iter_mut().enumerate() {
                *y = d.y[i] - cols.iter().zip(&c).map(|(col, c)| c * col[i]).sum::<f64>();
            }
        }
    }
    frequencies.sort_by(f64::total_cmp);
    let c = solve(&frequencies).map_or_else(|| vec![1.0; 2 * terms], |(c, _)| c);
    frequencies
        .iter()
        .zip(c.as_chunks::<2>().0)
        .flat_map(|(&w, c)| {
            let phase = c[0].atan2(c[1]) - w * d.x[0];
            let phase = (phase + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            [c[0].hypot(c[1]), w, phase]
        })
        .collect()
}

fn refine_frequencies(w: &mut [f64], bin: f64, solve: &impl Fn(&[f64]) -> Option<(Vec<f64>, f64)>) {
    for k in 0..w.len() {
        let f = w[k];
        let mut trial = w.to_vec();
        w[k] = golden(
            |f| {
                trial[k] = f;
                solve(&trial).map_or(f64::INFINITY, |(_, rss)| rss)
            },
            (f - 0.4 * bin).max(0.1 * bin),
            f + 0.4 * bin,
            18,
        );
    }
}

pub(super) fn rational(d: &Data, m: usize, n: usize) -> Vec<f64> {
    let d = d.reduced(MAX_GRID_POINTS);
    let scale =
        d.x.iter()
            .map(|x| x.abs())
            .fold(0.0_f64, f64::max)
            .max(f64::MIN_POSITIVE);
    let u: Vec<_> = d.x.iter().map(|x| x / scale).collect();
    let column = |k| u.iter().map(move |x| x.powi(k as i32));
    // P(u) − y Σ b_k u^k = y u^n, with the coefficient of u^n fixed to 1.
    let mut cols: Vec<Vec<f64>> = (0..=m).map(|k| column(k).collect()).collect();
    cols.extend((0..n).map(|k| column(k).zip(&d.y).map(|(x, y)| -x * y).collect()));
    let rhs: Vec<_> = column(n).zip(&d.y).map(|(x, y)| x * y).collect();
    let mut p = lstsq(&cols, &rhs).map_or_else(
        || {
            let mut p = vec![0.0; m + n + 1];
            p[0] = 2.0 * median(&d.y);
            p[m + 1] = 2.0;
            p
        },
        |(c, _)| c,
    );
    for (k, c) in p[..=m].iter_mut().enumerate() {
        *c *= scale.powi(n as i32 - k as i32);
    }
    for (k, c) in p[m + 1..].iter_mut().enumerate() {
        *c *= scale.powi((n - k) as i32);
    }
    p
}

pub(super) fn power(d: &Data, offset: bool) -> Vec<f64> {
    let d = d.positive_x(f64::ln);
    if d.len() < 2 {
        return Vec::new();
    }
    let d = d.reduced(MAX_GRID_POINTS);
    let fit = |b: f64| {
        let mut cols = vec![d.x.iter().map(|x| (b * x).exp()).collect()];
        if offset {
            cols.push(vec![1.0; d.len()]);
        }
        lstsq(&cols, &d.y)
    };
    let (lo, hi) =
        d.y.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &y| {
                (lo.min(y), hi.max(y))
            });
    let mut offsets = vec![0.0];
    if offset {
        for f in [0.001, 0.03, 0.2, 1.0, 5.0] {
            offsets.extend([lo - f * (hi - lo), hi + f * (hi - lo)]);
        }
    }
    let mut best = None;
    for c in offsets {
        let mut x = Vec::new();
        let mut y = Vec::new();
        for (&lx, &v) in d.x.iter().zip(&d.y) {
            if v != c {
                x.push(lx);
                y.push((v - c).abs().ln());
            }
        }
        if let Some((p, _)) = lstsq(&[vec![1.0; x.len()], x], &y) {
            let b = p[1];
            let width = 0.6 * b.abs().max(0.25);
            let b = golden(
                |b| fit(b).map_or(f64::INFINITY, |s| s.1),
                b - width,
                b + width,
                24,
            );
            if let Some((a, rss)) = fit(b)
                && best.as_ref().is_none_or(|(_, _, score)| rss < *score)
            {
                best = Some((a, b, rss));
            }
        }
    }
    best.map_or_else(Vec::new, |(a, b, _)| {
        if offset {
            vec![a[0], b, a[1]]
        } else {
            vec![a[0], b]
        }
    })
}

pub(super) fn weibull(d: &Data, amplitude: bool) -> Vec<f64> {
    let d = d.reduced(MAX_GRID_POINTS);
    let scale =
        d.x.iter()
            .copied()
            .fold(0.0_f64, f64::max)
            .max(f64::MIN_POSITIVE);
    let u: Vec<_> = d.x.iter().map(|x| x.max(0.0) / scale).collect();
    let mut best = None;
    for b in log_grid(0.03, 4.0, 24) {
        for c in log_grid(0.2, 12.0, 20) {
            let basis: Vec<_> = u.iter().map(|x| -(-(x / b).powf(c)).exp_m1()).collect();
            let (a, rss) = if amplitude {
                let Some((a, rss)) = lstsq(&[basis], &d.y) else {
                    continue;
                };
                (a[0], rss)
            } else {
                (
                    1.0,
                    basis.iter().zip(&d.y).map(|(f, y)| (f - y).powi(2)).sum(),
                )
            };
            if best.as_ref().is_none_or(|(_, _, _, score)| rss < *score) {
                best = Some((a, b * scale, c, rss));
            }
        }
    }
    best.map_or_else(
        Vec::new,
        |(a, b, c, _)| {
            if amplitude { vec![a, b, c] } else { vec![b, c] }
        },
    )
}

/// Dominant angular frequency and the sine fit `y ≈ c + a sin(ω(x − xr)) + b cos(ω(x − xr))`
/// with `xr` the centre of the data. The frequency comes from [`periodogram_peak`] (and a scan
/// of the lowest frequencies) and is refined by a golden-section search on the residual of the
/// linear fit, on data averaged down to [`POINTS_PER_CYCLE`] points per period. Returns
/// `(ω, c, a, b, xr)`.
pub(crate) fn sine(d: &Data) -> Option<(f64, f64, f64, f64, f64)> {
    use std::f64::consts::PI;
    let n = d.len();
    if n < 4 || d.x[n - 1] <= d.x[0] {
        return None;
    }
    let span = d.span();
    let xr = 0.5 * (d.x[0] + d.x[n - 1]);
    let max_cycles = (n as f64 / 2.0).max(2.0);
    let rad = |cycles: f64| 2.0 * PI * cycles / span;
    let fit = |d: &Data, w: f64| {
        let (s, c): (Vec<f64>, Vec<f64>) = d.x.iter().map(|x| (w * (x - xr)).sin_cos()).unzip();
        lstsq(&[vec![1.0; d.len()], s, c], &d.y)
    };
    let rss = |d: &Data, w: f64| fit(d, w).map_or(f64::INFINITY, |r| r.1);

    // Low frequencies: a scan in steps of 0.05 cycles, as a periodogram cannot resolve them.
    let low = d.reduced(MAX_GRID_POINTS);
    let step = rad(0.05);
    let mut scan: Option<(f64, f64)> = None;
    let mut w = rad(0.4);
    while w <= rad(LOW_CYCLES.min(max_cycles)) + 0.5 * step {
        let r = rss(&low, w);
        if scan.is_none_or(|b| r < b.1) {
            scan = Some((w, r));
        }
        w += step;
    }
    let peak = periodogram_peak(d, LOW_CYCLES.min(max_cycles), max_cycles).map(rad);
    let data = reduced_for_frequency(d, peak.unwrap_or(0.0));
    let data = &*data;
    // The better candidate, refined within its uncertainty: one scan step, or half a cycle
    // around the interpolated periodogram peak.
    let (w0, half) = match (scan, peak) {
        (Some((ws, _)), Some(wp)) if rss(data, wp) < rss(data, ws) => (wp, rad(0.5)),
        (Some((ws, _)), _) => (ws, step),
        (None, Some(wp)) => (wp, rad(0.5)),
        (None, None) => return None,
    };
    let w = golden(|w| rss(data, w), (w0 - half).max(0.5 * w0), w0 + half, 40);
    let (c, _) = fit(data, w)?;
    Some((w, c[0], c[1], c[2], xr))
}
