//! LOWESS, a port of `clowess` from R's `stats` package (Cleveland 1979, 1981).

use super::SmoothError;

/// Parameters of [`lowess`]; the defaults are those of R's `lowess()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LowessOptions {
    /// Fraction of the points used for each local fit (R's `f`), in `(0, 1]`. Default 2/3.
    pub frac: f64,
    /// Number of robustifying iterations (R's `iter`). Default 3; 0 gives plain local
    /// linear regression.
    pub iterations: usize,
    /// Points closer than `delta` in x to the last fitted point are linearly interpolated
    /// instead of fitted (R's `delta`). `None` means 1 % of the x range.
    pub delta: Option<f64>,
}

impl Default for LowessOptions {
    fn default() -> Self {
        Self {
            frac: 2.0 / 3.0,
            iterations: 3,
            delta: None,
        }
    }
}

/// LOWESS smoothing of `y` against `x`, with R's `lowess()` algorithm.
///
/// Locally weighted linear regression with tricube weights over the nearest
/// `⌊frac·n⌋` points, followed by `iterations` robustifying passes with bisquare weights of
/// the residuals scaled by 6 × their median absolute value. As in R, the robustifying passes
/// stop early when that median is (nearly) zero, e.g. for data that are mostly exactly
/// linear. `x` need not be sorted; the
/// fitted values are returned in the input order (R returns them sorted by x). Points with
/// a non-finite x or y are skipped and get NaN.
pub fn lowess(x: &[f64], y: &[f64], opts: &LowessOptions) -> Result<Vec<f64>, SmoothError> {
    if x.len() != y.len() {
        return Err(SmoothError::LengthMismatch {
            x: x.len(),
            y: y.len(),
        });
    }
    if !(opts.frac > 0.0 && opts.frac <= 1.0) {
        return Err(SmoothError::InvalidParameter(format!(
            "LOWESS fraction must be in (0, 1], got {}",
            opts.frac
        )));
    }
    if opts.delta.is_some_and(|d| d.is_nan() || d < 0.0) {
        return Err(SmoothError::InvalidParameter(
            "LOWESS delta must be non-negative".into(),
        ));
    }
    let mut order: Vec<usize> = (0..x.len())
        .filter(|&i| x[i].is_finite() && y[i].is_finite())
        .collect();
    // Stable, like R's order().
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let xs: Vec<f64> = order.iter().map(|&i| x[i]).collect();
    let ys: Vec<f64> = order.iter().map(|&i| y[i]).collect();
    let delta = opts.delta.unwrap_or_else(|| {
        xs.last()
            .zip(xs.first())
            .map_or(0.0, |(l, f)| 0.01 * (l - f))
    });
    let fitted = clowess(&xs, &ys, opts.frac, opts.iterations, delta);
    let mut out = vec![f64::NAN; x.len()];
    for (&i, v) in order.iter().zip(fitted) {
        out[i] = v;
    }
    Ok(out)
}

/// R's `clowess` on x-sorted data (0-based translation of the 1-based original).
fn clowess(x: &[f64], y: &[f64], f: f64, nsteps: usize, delta: f64) -> Vec<f64> {
    let n = x.len();
    let mut ys = vec![0.0; n];
    if n < 2 {
        ys.copy_from_slice(y);
        return ys;
    }
    let mut rw = vec![0.0; n];
    let mut res = vec![0.0; n];
    // At least two, at most n points.
    let ns = ((f * n as f64 + 1e-7) as usize).clamp(2, n);

    for iter in 1..=nsteps + 1 {
        // Window [nleft, nright] (inclusive), last estimated point, current point.
        let mut nleft = 0;
        let mut nright = ns - 1;
        let mut last: Option<usize> = None;
        let mut i = 0;
        loop {
            if nright < n - 1 {
                // Move the window right if that decreases its radius.
                let d1 = x[i] - x[nleft];
                let d2 = x[nright + 1] - x[i];
                if d1 > d2 {
                    nleft += 1;
                    nright += 1;
                    continue;
                }
            }
            let fit = lowest(x, y, x[i], nleft, nright, &mut res, iter > 1, &rw);
            ys[i] = fit.unwrap_or(y[i]);
            // Interpolate skipped points.
            if let Some(l) = last
                && l + 1 < i
            {
                let denom = x[i] - x[l];
                for j in l + 1..i {
                    let alpha = (x[j] - x[l]) / denom;
                    ys[j] = alpha * ys[i] + (1.0 - alpha) * ys[l];
                }
            }
            let mut l = i;
            let cut = x[l] + delta;
            let mut k = l + 1;
            while k < n {
                if x[k] > cut {
                    break;
                }
                if x[k] == x[l] {
                    ys[k] = ys[l];
                    l = k;
                }
                k += 1;
            }
            last = Some(l);
            i = (l + 1).max(k - 1);
            if l >= n - 1 {
                break;
            }
        }
        for k in 0..n {
            res[k] = y[k] - ys[k];
        }
        let sc = res.iter().map(|r| r.abs()).sum::<f64>() / n as f64;
        if iter > nsteps {
            break;
        }
        for k in 0..n {
            rw[k] = res[k].abs();
        }
        // cmad = 6 · median(|res|).
        let m1 = n / 2;
        let cmad = {
            let (_, &mut a, _) = rw.select_nth_unstable_by(m1, f64::total_cmp);
            if n.is_multiple_of(2) {
                let m2 = n - m1 - 1;
                let (_, &mut b, _) = rw.select_nth_unstable_by(m2, f64::total_cmp);
                3.0 * (a + b)
            } else {
                6.0 * a
            }
        };
        if cmad < 1e-7 * sc {
            break;
        }
        let c9 = 0.999 * cmad;
        let c1 = 0.001 * cmad;
        for k in 0..n {
            let r = res[k].abs();
            rw[k] = if r <= c1 {
                1.0
            } else if r <= c9 {
                let u = r / cmad;
                (1.0 - u * u).powi(2)
            } else {
                0.0
            };
        }
    }
    ys
}

/// R's `lowest`: the local weighted linear fit at `xs` over `[nleft, nright]` (extended to
/// the right over ties). `w` is workspace; `rw` the robustness weights if `userw`. `None` if
/// all weights are zero.
#[allow(clippy::too_many_arguments)]
fn lowest(
    x: &[f64],
    y: &[f64],
    xs: f64,
    nleft: usize,
    nright: usize,
    w: &mut [f64],
    userw: bool,
    rw: &[f64],
) -> Option<f64> {
    let n = x.len();
    let range = x[n - 1] - x[0];
    let h = (xs - x[nleft]).max(x[nright] - xs);
    let h9 = 0.999 * h;
    let h1 = 0.001 * h;
    let mut a = 0.0;
    let mut j = nleft;
    while j < n {
        w[j] = 0.0;
        let r = (x[j] - xs).abs();
        if r <= h9 {
            w[j] = if r <= h1 {
                1.0
            } else {
                let u = r / h;
                (1.0 - u * u * u).powi(3)
            };
            if userw {
                w[j] *= rw[j];
            }
            a += w[j];
        } else if x[j] > xs {
            break;
        }
        j += 1;
    }
    // Rightmost point (may be beyond nright because of ties).
    let nrt = j - 1;
    if a <= 0.0 {
        return None;
    }
    for wj in &mut w[nleft..=nrt] {
        *wj /= a;
    }
    if h > 0.0 {
        // Linear fit about the weighted centre of the x values.
        let a: f64 = (nleft..=nrt).map(|j| w[j] * x[j]).sum();
        let mut b = xs - a;
        let c: f64 = (nleft..=nrt).map(|j| w[j] * (x[j] - a) * (x[j] - a)).sum();
        if c.sqrt() > 0.001 * range {
            b /= c;
            for j in nleft..=nrt {
                w[j] *= b * (x[j] - a) + 1.0;
            }
        }
    }
    Some((nleft..=nrt).map(|j| w[j] * y[j]).sum())
}
