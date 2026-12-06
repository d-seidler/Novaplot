//! Small numerical helpers shared by the time-series modules: Nelder–Mead minimisation,
//! dense linear algebra, ordinary least squares and a numerical Hessian.

use crate::stats::{Distribution, StatsError};

/// Standard normal quantile.
pub(crate) fn qnorm(p: f64) -> f64 {
    Distribution::Normal { mean: 0.0, sd: 1.0 }.quantile(p)
}

/// Linear interpolation in the table `(xs, ys)` (any order of `xs`), clamped to the end
/// values outside it (R `approx(…, rule = 2)`). Also returns whether `x` was outside.
pub(crate) fn approx_rule2(xs: &[f64], ys: &[f64], x: f64) -> (f64, bool) {
    let mut pts: Vec<(f64, f64)> = xs.iter().copied().zip(ys.iter().copied()).collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    if x <= first.0 {
        return (first.1, x < first.0);
    }
    if x >= last.0 {
        return (last.1, x > last.0);
    }
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return (y0 + (y1 - y0) * (x - x0) / (x1 - x0), false);
        }
    }
    (last.1, false)
}

/// One Nelder–Mead run; non-finite function values count as +∞.
fn nelder_mead_once(
    f: &mut dyn FnMut(&[f64]) -> f64,
    x0: &[f64],
    step: &[f64],
    max_eval: usize,
    report: &dyn Fn(f64) -> Result<(), StatsError>,
) -> Result<(Vec<f64>, f64), StatsError> {
    let n = x0.len();
    let mut eval = |p: &[f64]| {
        let v = f(p);
        if v.is_finite() { v } else { f64::INFINITY }
    };
    if n == 0 {
        return Ok((Vec::new(), eval(x0)));
    }
    let mut pts: Vec<Vec<f64>> = vec![x0.to_vec()];
    for i in 0..n {
        let mut p = x0.to_vec();
        p[i] += step[i];
        pts.push(p);
    }
    let mut vals: Vec<f64> = pts.iter().map(|p| eval(p)).collect();
    let mut evals = n + 1;
    loop {
        report(evals.min(max_eval) as f64 / max_eval as f64)?;
        let mut idx: Vec<usize> = (0..=n).collect();
        idx.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
        pts = idx.iter().map(|&i| pts[i].clone()).collect();
        vals = idx.iter().map(|&i| vals[i]).collect();
        let spread = vals[n] - vals[0];
        let size = pts[1..]
            .iter()
            .flat_map(|p| p.iter().zip(&pts[0]).map(|(a, b)| (a - b).abs()))
            .fold(0.0f64, f64::max);
        let scale = pts[0].iter().fold(1.0f64, |m, v| m.max(v.abs()));
        if evals >= max_eval
            || (spread <= 1e-15 * (vals[0].abs() + 1e-300) + 1e-300 && size <= 1e-9 * scale)
            || size <= 1e-13 * scale
        {
            break;
        }
        let centroid: Vec<f64> = (0..n)
            .map(|j| pts[..n].iter().map(|p| p[j]).sum::<f64>() / n as f64)
            .collect();
        let along = |t: f64| -> Vec<f64> {
            centroid
                .iter()
                .zip(&pts[n])
                .map(|(c, w)| c + t * (c - w))
                .collect()
        };
        let r = along(1.0);
        let fr = eval(&r);
        evals += 1;
        if fr < vals[0] {
            let e = along(2.0);
            let fe = eval(&e);
            evals += 1;
            if fe < fr {
                pts[n] = e;
                vals[n] = fe;
            } else {
                pts[n] = r;
                vals[n] = fr;
            }
        } else if fr < vals[n - 1] {
            pts[n] = r;
            vals[n] = fr;
        } else {
            let (c, fc) = if fr < vals[n] {
                let c = along(0.5);
                let fc = eval(&c);
                (c, fc)
            } else {
                let c = along(-0.5);
                let fc = eval(&c);
                (c, fc)
            };
            evals += 1;
            if fc < fr.min(vals[n]) {
                pts[n] = c;
                vals[n] = fc;
            } else {
                for i in 1..=n {
                    let p: Vec<f64> = pts[i]
                        .iter()
                        .zip(&pts[0])
                        .map(|(v, b)| b + 0.5 * (v - b))
                        .collect();
                    vals[i] = eval(&p);
                    pts[i] = p;
                }
                evals += n;
            }
        }
    }
    Ok((pts.swap_remove(0), vals[0]))
}

/// Minimises `f` by Nelder–Mead from `x0` (initial simplex steps `step`), restarting from
/// the best point until a restart no longer improves it.
pub(crate) fn minimize(
    f: &mut dyn FnMut(&[f64]) -> f64,
    x0: &[f64],
    step: &[f64],
) -> (Vec<f64>, f64) {
    minimize_with_progress(f, x0, step, &|_| Ok(())).expect("no cancellation requested")
}

/// Minimises as in [`minimize`], checking progress on each simplex iteration and restart.
pub(crate) fn minimize_with_progress(
    f: &mut dyn FnMut(&[f64]) -> f64,
    x0: &[f64],
    step: &[f64],
    report: &dyn Fn(f64) -> Result<(), StatsError>,
) -> Result<(Vec<f64>, f64), StatsError> {
    let max_eval = 2000 + 400 * x0.len();
    let (mut x, mut fx) = nelder_mead_once(f, x0, step, max_eval, &|v| report(v / 9.0))?;
    for round in 0..8 {
        let scale = 0.5f64.powi(round);
        let s: Vec<f64> = step.iter().map(|v| v * scale).collect();
        let (x2, f2) = nelder_mead_once(f, &x, &s, max_eval, &|v| {
            report((f64::from(round + 1) + v) / 9.0)
        })?;
        let better = f2 < fx - 1e-13 * fx.abs();
        if f2 <= fx {
            x = x2;
            fx = f2;
        }
        if !better {
            break;
        }
    }
    Ok((x, fx))
}

/// Solves the dense `n × n` system `a x = b` (row-major) by Gaussian elimination with
/// partial pivoting; `None` if singular.
pub(crate) fn solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut m = a.to_vec();
    let mut x = b.to_vec();
    for col in 0..n {
        let piv =
            (col..n).max_by(|&i, &j| m[i * n + col].abs().total_cmp(&m[j * n + col].abs()))?;
        if m[piv * n + col] == 0.0 || !m[piv * n + col].is_finite() {
            return None;
        }
        if piv != col {
            for k in 0..n {
                m.swap(piv * n + k, col * n + k);
            }
            x.swap(piv, col);
        }
        let d = m[col * n + col];
        for i in col + 1..n {
            let f = m[i * n + col] / d;
            if f != 0.0 {
                for k in col..n {
                    m[i * n + k] -= f * m[col * n + k];
                }
                x[i] -= f * x[col];
            }
        }
    }
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| m[i * n + k] * x[k]).sum();
        x[i] = (x[i] - s) / m[i * n + i];
    }
    Some(x)
}

/// Inverse of the dense `n × n` matrix `a` (row-major); `None` if singular.
pub(crate) fn invert(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut inv = vec![0.0; n * n];
    for j in 0..n {
        let mut e = vec![0.0; n];
        e[j] = 1.0;
        let col = solve(a, &e, n)?;
        for i in 0..n {
            inv[i * n + j] = col[i];
        }
    }
    Some(inv)
}

/// Ordinary least squares fit.
pub(crate) struct Ols {
    /// Coefficients, one per column.
    pub coef: Vec<f64>,
    /// Standard errors of the coefficients.
    pub se: Vec<f64>,
    /// Residuals.
    pub resid: Vec<f64>,
    /// Residual sum of squares.
    pub rss: f64,
}

/// Least squares of `y` on the columns `cols` (include a column of ones for an intercept).
/// The columns are centred and scaled internally for the normal equations.
pub(crate) fn ols(cols: &[Vec<f64>], y: &[f64]) -> Option<Ols> {
    let (n, k) = (y.len(), cols.len());
    if n <= k {
        return None;
    }
    // Scale columns to unit norm for conditioning.
    let norms: Vec<f64> = cols
        .iter()
        .map(|c| c.iter().map(|v| v * v).sum::<f64>().sqrt())
        .collect();
    if norms.contains(&0.0) {
        return None;
    }
    let mut xtx = vec![0.0; k * k];
    let mut xty = vec![0.0; k];
    for i in 0..k {
        for j in 0..=i {
            let s: f64 =
                (0..n).map(|t| cols[i][t] * cols[j][t]).sum::<f64>() / (norms[i] * norms[j]);
            xtx[i * k + j] = s;
            xtx[j * k + i] = s;
        }
        xty[i] = (0..n).map(|t| cols[i][t] * y[t]).sum::<f64>() / norms[i];
    }
    let inv = invert(&xtx, k)?;
    let mut coef: Vec<f64> = (0..k)
        .map(|i| (0..k).map(|j| inv[i * k + j] * xty[j]).sum::<f64>())
        .collect();
    let resid0: Vec<f64> = (0..n)
        .map(|t| y[t] - (0..k).map(|i| coef[i] * cols[i][t] / norms[i]).sum::<f64>())
        .collect();
    // One step of iterative refinement.
    let corr: Vec<f64> = (0..k)
        .map(|i| (0..n).map(|t| cols[i][t] * resid0[t]).sum::<f64>() / norms[i])
        .collect();
    for i in 0..k {
        coef[i] += (0..k).map(|j| inv[i * k + j] * corr[j]).sum::<f64>();
    }
    let resid: Vec<f64> = (0..n)
        .map(|t| y[t] - (0..k).map(|i| coef[i] * cols[i][t] / norms[i]).sum::<f64>())
        .collect();
    let rss: f64 = resid.iter().map(|r| r * r).sum();
    let s2 = rss / (n - k) as f64;
    let se = (0..k)
        .map(|i| (s2 * inv[i * k + i]).sqrt() / norms[i])
        .collect();
    let coef = coef.iter().zip(&norms).map(|(c, s)| c / s).collect();
    Some(Ols {
        coef,
        se,
        resid,
        rss,
    })
}

/// Central-difference Hessian of `f` at `x` (row-major), with steps `1e-4 · max(|xᵢ|, 0.1)`.
pub(crate) fn hessian(f: &mut dyn FnMut(&[f64]) -> f64, x: &[f64]) -> Vec<f64> {
    let k = x.len();
    let h: Vec<f64> = x.iter().map(|v| 1e-4 * v.abs().max(0.1)).collect();
    let mut at = |di: &[(usize, f64)]| {
        let mut p = x.to_vec();
        for &(i, d) in di {
            p[i] += d;
        }
        f(&p)
    };
    let f0 = at(&[]);
    let mut hess = vec![0.0; k * k];
    for i in 0..k {
        let fp = at(&[(i, h[i])]);
        let fm = at(&[(i, -h[i])]);
        hess[i * k + i] = (fp - 2.0 * f0 + fm) / (h[i] * h[i]);
        for j in 0..i {
            let fpp = at(&[(i, h[i]), (j, h[j])]);
            let fpm = at(&[(i, h[i]), (j, -h[j])]);
            let fmp = at(&[(i, -h[i]), (j, h[j])]);
            let fmm = at(&[(i, -h[i]), (j, -h[j])]);
            let v = (fpp - fpm - fmp + fmm) / (4.0 * h[i] * h[j]);
            hess[i * k + j] = v;
            hess[j * k + i] = v;
        }
    }
    hess
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nelder_mead_rosenbrock() {
        let mut f = |p: &[f64]| (1.0 - p[0]).powi(2) + 100.0 * (p[1] - p[0] * p[0]).powi(2);
        let (x, fx) = minimize(&mut f, &[-1.2, 1.0], &[0.1, 0.1]);
        assert!(fx < 1e-14, "{fx}");
        assert!(
            (x[0] - 1.0).abs() < 1e-6 && (x[1] - 1.0).abs() < 1e-6,
            "{x:?}"
        );
    }

    #[test]
    fn ols_line() {
        let t: Vec<f64> = (0..10).map(f64::from).collect();
        let y: Vec<f64> = t.iter().map(|v| 3.0 + 2.0 * v).collect();
        let fit = ols(&[vec![1.0; 10], t], &y).unwrap();
        assert!((fit.coef[0] - 3.0).abs() < 1e-12 && (fit.coef[1] - 2.0).abs() < 1e-12);
    }
}
