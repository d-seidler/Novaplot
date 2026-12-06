//! Interpolating and smoothing B-splines like `scipy.interpolate.splrep` (FITPACK `curfit`).

use crate::calculus::CalculusError;

/// A spline in B-spline form: knots `t`, coefficients `c` and degree `k` (the `(t, c, k)` of
/// `scipy.interpolate.splrep`), with the end knots repeated k + 1 times.
#[derive(Clone, Debug, PartialEq)]
pub struct BSpline {
    t: Vec<f64>,
    c: Vec<f64>,
    k: usize,
    residual: f64,
}

/// Fails unless `1 ≤ degree ≤ 5` and `smoothing` is finite and ≥ 0 (FITPACK's limits).
pub(super) fn check_params(degree: usize, smoothing: f64) -> Result<(), CalculusError> {
    if !(1..=5).contains(&degree) {
        return Err(CalculusError::InvalidParameter(format!(
            "B-spline degree must be 1 to 5, got {degree}"
        )));
    }
    if !(smoothing >= 0.0 && smoothing.is_finite()) {
        return Err(CalculusError::InvalidParameter(format!(
            "smoothing factor must be finite and ≥ 0, got {smoothing}"
        )));
    }
    Ok(())
}

impl BSpline {
    /// Fits a spline of degree `degree` (1 to 5) to the points, which must have finite,
    /// strictly increasing x; needs `degree + 1` points.
    ///
    /// - `smoothing = 0`: the interpolating spline on FITPACK's knots (the interior x for odd
    ///   degree, x midpoints for even degree), identical to `splrep(x, y, k=k, s=0)`. For
    ///   k = 3 this is the not-a-knot cubic spline.
    /// - `smoothing = s > 0`: as `splrep`, the spline with the least jumps of the k-th
    ///   derivative (`Σ jumps²`) whose sum of squared residuals is s (to 0.1 %). If the
    ///   least-squares polynomial of degree k already stays within s, that polynomial (no
    ///   interior knots) is returned, as FITPACK does. Otherwise all interpolation knots are
    ///   used (FITPACK adds knots one by one, so its spline can differ slightly).
    pub fn fit(x: &[f64], y: &[f64], degree: usize, smoothing: f64) -> Result<Self, CalculusError> {
        check_params(degree, smoothing)?;
        crate::calculus::check_len(x, y)?;
        let m = x.len();
        if m < degree + 1 {
            return Err(CalculusError::TooFewPoints {
                needed: degree + 1,
                got: m,
            });
        }
        let sorted = x.windows(2).all(|w| w[0] < w[1]);
        if !sorted || x.iter().chain(y).any(|v| !v.is_finite()) {
            return Err(CalculusError::InvalidParameter(
                "B-spline fit needs finite y and finite, strictly increasing x".into(),
            ));
        }
        let k = degree;
        if smoothing == 0.0 {
            return interpolating(x, y, k);
        }
        let mut t = vec![x[0]; k + 1];
        t.extend(std::iter::repeat_n(x[m - 1], k + 1));
        let poly = penalized(x, y, t, k, 0.0).ok_or_else(singular)?;
        if poly.residual <= smoothing {
            return Ok(poly);
        }
        smoothing_spline(x, y, k, smoothing).ok_or_else(singular)
    }

    /// The knots (end knots repeated degree + 1 times).
    pub fn knots(&self) -> &[f64] {
        &self.t
    }

    /// The B-spline coefficients (one per basis function).
    pub fn coefficients(&self) -> &[f64] {
        &self.c
    }

    /// The degree k.
    pub fn degree(&self) -> usize {
        self.k
    }

    /// Sum of squared residuals at the fitted points (FITPACK's `fp`; 0 when interpolating).
    pub fn residual(&self) -> f64 {
        self.residual
    }

    /// Value at `x`; outside the knot range the end polynomial pieces are continued.
    pub fn eval(&self, x: f64) -> f64 {
        if x.is_nan() {
            return f64::NAN;
        }
        let l = self.span(x);
        let n = basis(&self.t, self.k, l, x);
        n.iter()
            .enumerate()
            .map(|(r, b)| b * self.c[l - self.k + r])
            .sum()
    }

    /// The `order`-th derivative at `x` (order 0 is the value).
    pub fn derivative_at(&self, x: f64, order: usize) -> f64 {
        if order == 0 {
            return self.eval(x);
        }
        if order > self.k {
            return 0.0;
        }
        let mut d = self.derivative();
        for _ in 1..order {
            d = d.derivative();
        }
        d.eval(x)
    }

    /// The derivative spline (degree k − 1 on the knots without the outermost ones); needs
    /// k ≥ 1.
    fn derivative(&self) -> BSpline {
        let k = self.k;
        let c = (0..self.c.len() - 1)
            .map(|j| {
                let den = self.t[j + 1 + k] - self.t[j + 1];
                if den > 0.0 {
                    k as f64 * (self.c[j + 1] - self.c[j]) / den
                } else {
                    0.0
                }
            })
            .collect();
        BSpline {
            t: self.t[1..self.t.len() - 1].to_vec(),
            c,
            k: k - 1,
            residual: f64::NAN,
        }
    }

    /// Index l of the knot span `t[l] ≤ x < t[l + 1]`, clamped to the valid spans.
    fn span(&self, x: f64) -> usize {
        span(&self.t, self.k, self.c.len(), x)
    }
}

fn singular() -> CalculusError {
    CalculusError::InvalidParameter("B-spline system is singular".into())
}

/// Knot span of `x` among the `nc` basis functions of degree `k`.
fn span(t: &[f64], k: usize, nc: usize, x: f64) -> usize {
    t.partition_point(|&v| v <= x).clamp(k + 1, nc) - 1
}

/// The k + 1 B-splines of degree k that are nonzero on span `l`, at `x` (Cox–de Boor,
/// "The NURBS Book" A2.2; outside the span it gives the span's polynomials continued).
fn basis(t: &[f64], k: usize, l: usize, x: f64) -> Vec<f64> {
    let mut n = vec![0.0; k + 1];
    let (mut left, mut right) = (vec![0.0; k + 1], vec![0.0; k + 1]);
    n[0] = 1.0;
    for j in 1..=k {
        left[j] = x - t[l + 1 - j];
        right[j] = t[l + j] - x;
        let mut saved = 0.0;
        for r in 0..j {
            let tmp = n[r] / (right[r + 1] + left[j - r]);
            n[r] = saved + right[r + 1] * tmp;
            saved = left[j - r] * tmp;
        }
        n[j] = saved;
    }
    n
}

/// FITPACK's knots for interpolation: interior x for odd k, midpoints of x for even k.
fn interpolation_knots(x: &[f64], k: usize) -> Vec<f64> {
    let m = x.len();
    let mut t = vec![x[0]; k + 1];
    for l in 0..m - k - 1 {
        let j = k / 2 + 1 + l;
        t.push(if k % 2 == 1 {
            x[j]
        } else {
            0.5 * (x[j] + x[j - 1])
        });
    }
    t.extend(std::iter::repeat_n(x[m - 1], k + 1));
    t
}

/// The interpolating spline: the banded collocation system, solved by Gaussian elimination
/// without pivoting (B-spline collocation matrices are totally positive, de Boor 1976).
fn interpolating(x: &[f64], y: &[f64], k: usize) -> Result<BSpline, CalculusError> {
    let t = interpolation_knots(x, k);
    let n = x.len();
    let rows: Vec<(usize, Vec<f64>)> = x
        .iter()
        .map(|&v| {
            let l = span(&t, k, n, v);
            (l - k, basis(&t, k, l, v))
        })
        .collect();
    let kl = rows
        .iter()
        .enumerate()
        .map(|(i, r)| i.saturating_sub(r.0))
        .max();
    let ku = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.0 + k).saturating_sub(i))
        .max();
    let (kl, ku) = (kl.unwrap_or(0), ku.unwrap_or(0));
    let w = kl + ku + 1;
    // a[i·w + (j + kl − i)] = A[i][j].
    let mut a = vec![0.0; n * w];
    for (i, (first, vals)) in rows.iter().enumerate() {
        for (r, v) in vals.iter().enumerate() {
            a[i * w + first + r + kl - i] = *v;
        }
    }
    let at = |i: usize, j: usize| i * w + j + kl - i;
    let mut b = y.to_vec();
    for p in 0..n {
        let piv = a[at(p, p)];
        if piv == 0.0 || !piv.is_finite() {
            return Err(singular());
        }
        for i in p + 1..n.min(p + kl + 1) {
            let f = a[at(i, p)] / piv;
            if f == 0.0 {
                continue;
            }
            for j in p + 1..n.min(p + ku + 1) {
                a[at(i, j)] -= f * a[at(p, j)];
            }
            b[i] -= f * b[p];
        }
    }
    let mut c = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n.min(i + ku + 1)).map(|j| a[at(i, j)] * c[j]).sum();
        c[i] = (b[i] - s) / a[at(i, i)];
    }
    Ok(BSpline {
        t,
        c,
        k,
        residual: 0.0,
    })
}

/// Symmetric band matrix (lower half, half-bandwidth `w`).
struct SymBand {
    n: usize,
    w: usize,
    a: Vec<f64>,
}

impl SymBand {
    fn new(n: usize, w: usize) -> Self {
        SymBand {
            n,
            w,
            a: vec![0.0; n * (w + 1)],
        }
    }

    /// Index of `A[i][j]`, `j ≤ i ≤ j + w`.
    fn ix(&self, i: usize, j: usize) -> usize {
        i * (self.w + 1) + (i - j)
    }

    /// Adds `v · g gᵀ` for the dense vector `g` starting at row `first`.
    fn add_outer(&mut self, first: usize, g: &[f64], v: f64) {
        for (r, gr) in g.iter().enumerate() {
            for (s, gs) in g[..=r].iter().enumerate() {
                let ix = self.ix(first + r, first + s);
                self.a[ix] += v * gr * gs;
            }
        }
    }

    fn trace(&self) -> f64 {
        (0..self.n).map(|i| self.a[self.ix(i, i)]).sum()
    }

    /// Solves `(self + mu·other) c = rhs` by banded Cholesky; `None` if not positive definite.
    fn solve(&self, other: Option<(&SymBand, f64)>, rhs: &[f64]) -> Option<Vec<f64>> {
        let (n, w) = (self.n, self.w);
        let mut l = self.a.clone();
        if let Some((o, mu)) = other {
            for (a, b) in l.iter_mut().zip(&o.a) {
                *a += mu * b;
            }
        }
        for i in 0..n {
            for j in i.saturating_sub(w)..=i {
                let mut s = l[self.ix(i, j)];
                for q in i.saturating_sub(w)..j {
                    s -= l[self.ix(i, q)] * l[self.ix(j, q)];
                }
                if i == j {
                    // Not positive (or NaN): not positive definite.
                    if s.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                        return None;
                    }
                    l[self.ix(i, i)] = s.sqrt();
                } else {
                    l[self.ix(i, j)] = s / l[self.ix(j, j)];
                }
            }
        }
        let mut z = rhs.to_vec();
        for i in 0..n {
            let s: f64 = (i.saturating_sub(w)..i)
                .map(|q| l[self.ix(i, q)] * z[q])
                .sum();
            z[i] = (z[i] - s) / l[self.ix(i, i)];
        }
        for i in (0..n).rev() {
            let s: f64 = (i + 1..n.min(i + w + 1))
                .map(|q| l[self.ix(q, i)] * z[q])
                .sum();
            z[i] = (z[i] - s) / l[self.ix(i, i)];
        }
        Some(z)
    }
}

/// Normal equations `BᵀB`, `Bᵀy` of the least-squares fit on knots `t` (half-band k + 1).
fn normal_equations(x: &[f64], y: &[f64], t: &[f64], k: usize) -> (SymBand, Vec<f64>) {
    let nc = t.len() - k - 1;
    let mut g = SymBand::new(nc, k + 1);
    let mut rhs = vec![0.0; nc];
    for (&xv, &yv) in x.iter().zip(y) {
        let l = span(t, k, nc, xv);
        let b = basis(t, k, l, xv);
        g.add_outer(l - k, &b, 1.0);
        for (r, v) in b.iter().enumerate() {
            rhs[l - k + r] += v * yv;
        }
    }
    (g, rhs)
}

/// Spline with coefficients `c` and its residual at the points.
fn with_residual(x: &[f64], y: &[f64], t: Vec<f64>, k: usize, c: Vec<f64>) -> BSpline {
    let mut s = BSpline {
        t,
        c,
        k,
        residual: 0.0,
    };
    s.residual = x
        .iter()
        .zip(y)
        .map(|(&a, &b)| (b - s.eval(a)).powi(2))
        .sum();
    s
}

/// Least-squares spline on knots `t` with the jump penalty weighted by `mu` (0: none).
fn penalized(x: &[f64], y: &[f64], t: Vec<f64>, k: usize, mu: f64) -> Option<BSpline> {
    let (g, rhs) = normal_equations(x, y, &t, k);
    let p = (mu > 0.0).then(|| jump_penalty(&t, k));
    let c = g.solve(p.as_ref().map(|p| (p, mu)), &rhs)?;
    Some(with_residual(x, y, t, k, c))
}

/// `DᵀD` where row j of D maps the coefficients to the jump of the k-th derivative at the
/// j-th interior knot (FITPACK's `fpdisc`).
fn jump_penalty(t: &[f64], k: usize) -> SymBand {
    let nc = t.len() - k - 1;
    let mut p = SymBand::new(nc, k + 1);
    for j in k + 1..nc {
        let left = kth_derivative_weights(t, k, j - 1);
        let right = kth_derivative_weights(t, k, j);
        // Coefficients j − 1 − k ..= j.
        let mut d = vec![0.0; k + 2];
        for r in 0..=k {
            d[r] -= left[r];
            d[r + 1] += right[r];
        }
        p.add_outer(j - 1 - k, &d, 1.0);
    }
    p
}

/// Weights w with `s⁽ᵏ⁾ = Σ w_r c_{l−k+r}` on span l (the k-th derivative is constant there),
/// by k differencing steps `cᵢ ← p(cᵢ − cᵢ₋₁)/(tᵢ₊ₚ − tᵢ)`.
fn kth_derivative_weights(t: &[f64], k: usize, l: usize) -> Vec<f64> {
    let mut a: Vec<Vec<f64>> = (0..=k)
        .map(|r| (0..=k).map(|s| f64::from(u8::from(r == s))).collect())
        .collect();
    for step in 1..=k {
        let p = k - step + 1;
        for r in (k - p + 1..=k).rev() {
            let i = l - k + r;
            let f = p as f64 / (t[i + p] - t[i]);
            let new: Vec<f64> = a[r]
                .iter()
                .zip(&a[r - 1])
                .map(|(x, y)| f * (x - y))
                .collect();
            a[r] = new;
        }
    }
    a.swap_remove(k)
}

/// The smoothing spline on the interpolation knots whose residual is `s`: minimises
/// `Σ jumps² + residual/μ`; the residual grows with μ, which is found by bisection in log μ.
fn smoothing_spline(x: &[f64], y: &[f64], k: usize, s: f64) -> Option<BSpline> {
    let t = interpolation_knots(x, k);
    let (g, rhs) = normal_equations(x, y, &t, k);
    let p = jump_penalty(&t, k);
    let scale = g.trace() / p.trace().max(f64::MIN_POSITIVE);
    let fit = |q: f64| {
        let c = g.solve(Some((&p, scale * q.exp())), &rhs)?;
        Some(with_residual(x, y, t.clone(), k, c))
    };
    let (mut lo, mut hi) = (-40.0, 40.0);
    let mut best: Option<BSpline> = None;
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        match fit(mid) {
            Some(sp) => {
                let r = sp.residual;
                let better = best
                    .as_ref()
                    .is_none_or(|b| (b.residual - s).abs() > (r - s).abs());
                if better {
                    best = Some(sp);
                }
                if (r - s).abs() <= 1e-3 * s {
                    break;
                }
                if r > s {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            None => hi = mid,
        }
        if hi - lo < 1e-12 {
            break;
        }
    }
    best
}
