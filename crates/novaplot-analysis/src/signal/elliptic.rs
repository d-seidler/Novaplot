//! Complete elliptic integral of the first kind and Jacobi elliptic functions, as needed for
//! elliptic (Cauer) filter design. All functions take the *parameter* `m = k²`, like
//! `scipy.special.ellipk` / `ellipj`.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

/// Arithmetic-geometric mean of two positive numbers.
fn agm(mut a: f64, mut b: f64) -> f64 {
    for _ in 0..64 {
        if (a - b).abs() <= f64::EPSILON * a {
            break;
        }
        let mean = 0.5 * (a + b);
        b = (a * b).sqrt();
        a = mean;
    }
    0.5 * (a + b)
}

/// Complete elliptic integral of the first kind `K(m) = ∫₀^{π/2} dθ / √(1 − m sin²θ)`, like
/// `scipy.special.ellipk`, computed with the arithmetic-geometric mean.
///
/// `K(0) = π/2`, `K(1) = ∞`; NaN for `m > 1` or NaN input. Negative `m` is allowed.
pub fn ellipk(m: f64) -> f64 {
    if m.is_nan() || m > 1.0 {
        return f64::NAN;
    }
    if m == 1.0 {
        return f64::INFINITY;
    }
    PI / (2.0 * agm(1.0, (1.0 - m).sqrt()))
}

/// `K(1 − p)`, accurate for small `p` where `1 − p` would round, like `scipy.special.ellipkm1`.
///
/// `p = 0` gives ∞; NaN for `p < 0`.
pub fn ellipkm1(p: f64) -> f64 {
    if p.is_nan() || p < 0.0 {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::INFINITY;
    }
    PI / (2.0 * agm(1.0, p.sqrt()))
}

/// Jacobi elliptic functions `(sn, cn, dn, φ)` of `u` with parameter `0 ≤ m ≤ 1`, like
/// `scipy.special.ellipj` (Cephes `ellpj`: descending Landen / AGM scheme), where
/// `sn = sin φ`, `cn = cos φ` and φ is the amplitude.
///
/// Outside `0 ≤ m ≤ 1` all four values are NaN.
pub fn ellipj(u: f64, m: f64) -> (f64, f64, f64, f64) {
    if !(0.0..=1.0).contains(&m) || u.is_nan() {
        return (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    }
    if m < 1e-9 {
        let (t, b) = u.sin_cos();
        let ai = 0.25 * m * (u - t * b);
        return (t - ai * b, b + ai * t, 1.0 - 0.5 * m * t * t, u - ai);
    }
    if m >= 0.999_999_999_9 {
        let mut ai = 0.25 * (1.0 - m);
        let b = u.cosh();
        let t = u.tanh();
        let phi = 1.0 / b;
        let twon = b * u.sinh();
        let sn = t + ai * (twon - u) / (b * b);
        let ph = 2.0 * u.exp().atan() - PI / 2.0 + ai * (twon - u) / b;
        ai *= t * phi;
        return (sn, phi - ai * (twon - u), phi + ai * (twon + u), ph);
    }
    let mut a = [0.0; 16];
    let mut c = [0.0; 16];
    a[0] = 1.0;
    c[0] = m.sqrt();
    let mut b = (1.0 - m).sqrt();
    let mut twon = 1.0;
    let mut i = 0;
    while (c[i] / a[i]).abs() > f64::EPSILON && i < 15 {
        let ai = a[i];
        i += 1;
        c[i] = (ai - b) / 2.0;
        let t = (ai * b).sqrt();
        a[i] = (ai + b) / 2.0;
        b = t;
        twon *= 2.0;
    }
    let mut phi = twon * a[i] * u;
    let mut prev = phi;
    while i > 0 {
        let t = c[i] * phi.sin() / a[i];
        prev = phi;
        phi = (t.asin() + phi) / 2.0;
        i -= 1;
    }
    let (sn, cn) = phi.sin_cos();
    let denom = (phi - prev).cos();
    // Near u = K both cn and the denominator vanish; the identity dn² = 1 − m sn² is then the
    // more accurate choice.
    let dn = if denom.abs() < 1e-3 {
        (1.0 - m * sn * sn).sqrt()
    } else {
        cn / denom
    };
    (sn, cn, dn, phi)
}

/// Inverse Jacobi sn for complex `w` (`sn(z, m) = w`) by descending Landen transformations,
/// like scipy's private `_arc_jac_sn`.
fn arc_jac_sn(w: Complex64, m: f64) -> Complex64 {
    let complement = |kx: Complex64| ((1.0 - kx) * (1.0 + kx)).sqrt();
    let k = m.sqrt();
    if k >= 1.0 {
        return w.atanh();
    }
    let mut ks = vec![k];
    while *ks.last().expect("non-empty") != 0.0 && ks.len() < 32 {
        let kn = *ks.last().expect("non-empty");
        let kp = ((1.0 - kn) * (1.0 + kn)).sqrt();
        ks.push((1.0 - kp) / (1.0 + kp));
    }
    let big_k = ks[1..].iter().map(|kn| 1.0 + kn).product::<f64>() * PI / 2.0;
    let mut wn = w;
    for pair in ks.windows(2) {
        let (kn, knext) = (pair[0], pair[1]);
        wn = 2.0 * wn / ((1.0 + knext) * (1.0 + complement(kn * wn)));
    }
    big_k * (2.0 / PI) * wn.asin()
}

/// Real inverse of Jacobi sc with the complementary parameter: the imaginary part of
/// `arc_jac_sn(i·w, m)` (scipy's private `_arc_jac_sc1`).
pub(super) fn arc_jac_sc1(w: f64, m: f64) -> f64 {
    arc_jac_sn(Complex64::new(0.0, w), m).im
}

/// Solves the degree equation of an order-`n` elliptic filter for the parameter `m` given the
/// selectivity parameter `m1`, using nome series (scipy's private `_ellipdeg`).
pub(super) fn ellipdeg(n: usize, m1: f64) -> f64 {
    const MMAX: i32 = 7;
    let k1 = ellipk(m1);
    let k1p = ellipkm1(m1);
    let q1 = (-PI * k1p / k1).exp();
    let q = q1.powf(1.0 / n as f64);
    let num: f64 = (0..=MMAX).map(|i| q.powi(i * (i + 1))).sum();
    let den = 1.0 + 2.0 * (1..=MMAX + 1).map(|i| q.powi(i * i)).sum::<f64>();
    16.0 * q * (num / den).powi(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipk_reference_values() {
        // K(0) = π/2; K(0.5) = Γ(1/4)² / (4√π) (scipy.special.ellipk(0.5)).
        assert!((ellipk(0.0) - PI / 2.0).abs() < 1e-15);
        assert!((ellipk(0.5) - 1.854_074_677_301_372).abs() < 1e-14);
        // K(-1) = K(1/2)/√2 (imaginary-modulus transformation).
        assert!((ellipk(-1.0) - 1.854_074_677_301_372 / 2f64.sqrt()).abs() < 1e-14);
        assert_eq!(ellipk(1.0), f64::INFINITY);
        assert!(ellipk(1.5).is_nan());
        assert!((ellipkm1(0.5) - ellipk(0.5)).abs() < 1e-15);
        assert!((ellipkm1(1.0) - PI / 2.0).abs() < 1e-15);
        assert_eq!(ellipkm1(0.0), f64::INFINITY);
        assert!(ellipkm1(-1.0).is_nan());
        // K(1 − p) ≈ ln(4/√p) for tiny p.
        let p = 1e-20;
        assert!((ellipkm1(p) - (4.0 / p.sqrt()).ln()).abs() < 1e-12);
    }

    #[test]
    fn ellipj_identities() {
        for &m in &[0.0, 1e-12, 0.1, 0.5, 0.9, 0.999, 1.0 - 1e-12, 1.0] {
            for &u in &[-2.0, -0.3, 0.0, 0.7, 1.5, 3.0] {
                let (sn, cn, dn, ph) = ellipj(u, m);
                assert!((sn * sn + cn * cn - 1.0).abs() < 1e-12, "m={m} u={u}");
                assert!((dn * dn + m * sn * sn - 1.0).abs() < 1e-9, "m={m} u={u}");
                assert!((ph.sin() - sn).abs() < 1e-9, "m={m} u={u}");
                // d sn / du = cn dn
                let h = 1e-6;
                let d = (ellipj(u + h, m).0 - ellipj(u - h, m).0) / (2.0 * h);
                assert!(
                    (d - cn * dn).abs() < 1e-6,
                    "m={m} u={u}: {d} vs {}",
                    cn * dn
                );
            }
        }
        // Limits: m = 0 → sin/cos, m = 1 → tanh/sech.
        let (sn, cn, dn, _) = ellipj(0.8, 0.0);
        assert!((sn - 0.8f64.sin()).abs() < 1e-15 && (cn - 0.8f64.cos()).abs() < 1e-15);
        assert_eq!(dn, 1.0);
        let (sn, cn, dn, _) = ellipj(0.8, 1.0);
        assert!((sn - 0.8f64.tanh()).abs() < 1e-15);
        assert!((cn - 1.0 / 0.8f64.cosh()).abs() < 1e-15 && (dn - cn).abs() < 1e-15);
        // sn(K) = 1, cn(K) = 0, dn(K) = √(1−m).
        let m = 0.7;
        let (sn, cn, dn, _) = ellipj(ellipk(m), m);
        assert!((sn - 1.0).abs() < 1e-13 && cn.abs() < 1e-7);
        assert!((dn - (1.0 - m).sqrt()).abs() < 1e-12);
        assert!(ellipj(0.5, 1.5).0.is_nan());
    }

    #[test]
    fn inverse_sn_and_degree_equation() {
        // arc_jac_sn inverts sn on the real axis.
        for &m in &[0.0, 0.3, 0.9] {
            let u = 0.6;
            let w = ellipj(u, m).0;
            let z = arc_jac_sn(Complex64::new(w, 0.0), m);
            assert!((z.re - u).abs() < 1e-12 && z.im.abs() < 1e-12, "m={m}: {z}");
        }
        // sc(u | 1−m) = sn/cn; with sn(i v | m) = i sc(v | 1−m) (Jacobi imaginary transform),
        // arc_jac_sc1 inverts sc for the complementary parameter.
        let (m, v) = (0.4, 0.9);
        let (sn, cn, _, _) = ellipj(v, 1.0 - m);
        assert!((arc_jac_sc1(sn / cn, m) - v).abs() < 1e-12);
        // Degree equation: n K'(m)/K(m) = K'(m1)/K(m1).
        let m1 = 1e-4;
        for n in 1..6 {
            let m = ellipdeg(n, m1);
            let lhs = n as f64 * ellipkm1(m) / ellipk(m);
            let rhs = ellipkm1(m1) / ellipk(m1);
            assert!((lhs - rhs).abs() < 1e-9 * rhs, "n={n}: {lhs} vs {rhs}");
        }
    }
}
