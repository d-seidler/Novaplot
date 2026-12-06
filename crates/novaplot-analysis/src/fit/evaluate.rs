//! Calculus and inverse evaluation of fitted functions.

/// First or second derivative from a centered five-point stencil. The scale sets the
/// step near zero. At a domain boundary, use a one-sided stencil inside the domain.
pub fn derivative(f: &impl Fn(f64) -> f64, x: f64, scale: f64, order: usize) -> f64 {
    // A dyadic step keeps the stencil symmetric on large, offset coordinates.
    let h = ((if order == 1 { 0.0007 } else { 0.0015 }) * scale)
        .max(32.0 * f64::EPSILON * x.abs())
        .max(f64::MIN_POSITIVE)
        .log2()
        .round()
        .exp2();
    let y = f(x);
    let m = f(x - h) - y;
    let p = f(x + h) - y;
    let mm = f(x - 2.0 * h) - y;
    let pp = f(x + 2.0 * h) - y;
    if [m, p, mm, pp].into_iter().all(f64::is_finite) {
        return if order == 1 {
            ((mm - pp) + 8.0 * (p - m)) / (12.0 * h)
        } else {
            (16.0 * (p + m) - pp - mm) / (12.0 * h * h)
        };
    }
    let sign = if p.is_finite() { 1.0 } else { -1.0 };
    let [a, b, c, d] = [1.0, 2.0, 3.0, 4.0].map(|i| f(x + sign * i * h) - y);
    if order == 1 {
        sign * (48.0 * a - 36.0 * b + 16.0 * c - 3.0 * d) / (12.0 * h)
    } else {
        (-104.0 * a + 114.0 * b - 56.0 * c + 11.0 * d) / (12.0 * h * h)
    }
}

/// Integral by composite adaptive Simpson quadrature, with a bounded subdivision depth.
pub fn integral(f: &impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    const PANELS: usize = 32;
    let mut x = a;
    let mut y = f(a);
    let mut sum = 0.0;
    for i in 1..=PANELS {
        let next = if i == PANELS {
            b
        } else {
            a + (b - a) * (i as f64 / PANELS as f64)
        };
        let fy = f(next);
        let mid = f(x.midpoint(next));
        let estimate = simpson(x, next, [y, mid, fy]);
        let tol = (next - x).abs() * 1e-10 * y.abs().max(mid.abs()).max(fy.abs());
        sum += simpson_refine(f, [x, next], [y, mid, fy], estimate, tol, 14);
        (x, y) = (next, fy);
    }
    sum
}

fn simpson(a: f64, b: f64, [left, mid, right]: [f64; 3]) -> f64 {
    (b - a) / 6.0 * (left + 4.0 * mid + right)
}

fn simpson_refine(
    f: &impl Fn(f64) -> f64,
    [a, b]: [f64; 2],
    [fa, fm, fb]: [f64; 3],
    whole: f64,
    tol: f64,
    depth: usize,
) -> f64 {
    let m = a.midpoint(b);
    let left = f(a.midpoint(m));
    let right = f(m.midpoint(b));
    let lo = simpson(a, m, [fa, left, fm]);
    let hi = simpson(m, b, [fm, right, fb]);
    let error = lo + hi - whole;
    if depth == 0 || !error.is_finite() || error.abs() <= 15.0 * tol {
        return lo + hi + error / 15.0;
    }
    simpson_refine(f, [a, m], [fa, left, fm], lo, tol / 2.0, depth - 1)
        + simpson_refine(f, [m, b], [fm, right, fb], hi, tol / 2.0, depth - 1)
}

/// Solve within a sign-changing bracket with Brent's safeguarded interpolation.
/// A discontinuity that changes sign without reaching zero gives no root.
pub fn brent(f: &impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> Option<f64> {
    let (mut fa, mut fb) = (f(a), f(b));
    if !fa.is_finite() || !fb.is_finite() {
        return None;
    }
    if fa == 0.0 || fb == 0.0 {
        return Some(if fa == 0.0 { a } else { b });
    }
    if fa.is_sign_positive() == fb.is_sign_positive() {
        return None;
    }
    let initial_residual = fa.abs().max(fb.abs());
    if fa.abs() < fb.abs() {
        std::mem::swap(&mut a, &mut b);
        std::mem::swap(&mut fa, &mut fb);
    }
    let (mut c, mut fc) = (a, fa);
    let mut d = c;
    let mut bisected = true;
    for _ in 0..128 {
        let tol = 4.0 * f64::EPSILON * a.abs().max(b.abs());
        if fb == 0.0 {
            return Some(b);
        }
        if (b - a).abs() <= tol || a.midpoint(b) == a || a.midpoint(b) == b {
            break;
        }
        let mut s = if fa != fc && fb != fc {
            a * (fb / (fa - fb)) * (fc / (fa - fc))
                + b * (fa / (fb - fa)) * (fc / (fb - fc))
                + c * (fa / (fc - fa)) * (fb / (fc - fb))
        } else {
            b - (fb / (fb - fa)) * (b - a)
        };
        let limit = a.midpoint(a.midpoint(b));
        let span = if bisected {
            (b - c).abs()
        } else {
            (c - d).abs()
        };
        bisected = !(limit.min(b)..=limit.max(b)).contains(&s)
            || (s - b).abs() >= span / 2.0
            || span < tol;
        if bisected {
            s = a.midpoint(b);
        }
        if s == b {
            s = a.midpoint(b);
        }
        let fs = f(s);
        if !fs.is_finite() {
            return None;
        }
        if fs == 0.0 {
            return Some(s);
        }
        d = c;
        (c, fc) = (b, fb);
        if fa.is_sign_positive() != fs.is_sign_positive() {
            (b, fb) = (s, fs);
        } else {
            (a, fa) = (s, fs);
        }
        if fa.abs() < fb.abs() {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut fa, &mut fb);
        }
    }
    (fb.abs() <= 1e-7 * initial_residual).then_some(b)
}

/// Finds isolated roots between successive monotonicity breaks, including stationary
/// roots at the breaks. Consecutive zero endpoints denote a flat interval.
pub fn roots(f: &impl Fn(f64) -> f64, breaks: &[f64]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    let Some(&first) = breaks.first() else {
        return out;
    };
    let mut left = f(first);
    if left == 0.0 {
        out.push([first, first]);
    }
    for pair in breaks.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let right = f(b);
        if left == 0.0 && right == 0.0 {
            if f(a.midpoint(b)) == 0.0 {
                if let Some(last) = out.last_mut().filter(|last| last[1] == a) {
                    last[1] = b;
                }
            } else {
                out.push([b, b]);
            }
        } else if right == 0.0 {
            out.push([b, b]);
        } else if left != 0.0
            && left.is_sign_positive() != right.is_sign_positive()
            && let Some(x) = brent(f, a, b)
        {
            out.push([x, x]);
        }
        left = right;
    }
    out
}
