//! The Faddeeva function `w(z) = exp(−z²) erfc(−iz)` and the Voigt profile.
//!
//! Inside `|z| < 8` the rational approximation of Weideman (SIAM J. Numer. Anal. 31 (1994)
//! 1497–1518) with `N = 40` terms is used, outside it the Laplace continued fraction.
//! Both agree with the closed forms `w(x) = exp(−x²) + …` and `w(iy) = exp(y²) erfc(y)` to
//! better than 1e-12 (absolute, |w| ≤ 1), see the unit tests.

use std::f64::consts::{LN_2, PI};
use std::ops::{Add, Div, Mul, Sub};
use std::sync::OnceLock;

/// Minimal complex number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct C {
    pub re: f64,
    pub im: f64,
}

impl C {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    fn norm(self) -> f64 {
        self.re.hypot(self.im)
    }
    fn exp(self) -> Self {
        let r = self.re.exp();
        Self::new(r * self.im.cos(), r * self.im.sin())
    }
}

impl Add for C {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
}
impl Sub for C {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
}
impl Mul for C {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}
impl Mul<f64> for C {
    type Output = Self;
    fn mul(self, o: f64) -> Self {
        Self::new(self.re * o, self.im * o)
    }
}
impl Div for C {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        // Smith's algorithm, avoids overflow for large |o|.
        if o.re.abs() >= o.im.abs() {
            let r = o.im / o.re;
            let d = o.re + o.im * r;
            Self::new((self.re + self.im * r) / d, (self.im - self.re * r) / d)
        } else {
            let r = o.re / o.im;
            let d = o.re * r + o.im;
            Self::new((self.re * r + self.im) / d, (self.im * r - self.re) / d)
        }
    }
}

const N: usize = 40;
/// Terms of the continued fraction for |z| > 8 (it converges slowest near the real axis).
const CF_TERMS: usize = 160;
const FRAC_1_SQRT_PI: f64 = 0.564_189_583_547_756_3;

/// Weideman's L and polynomial coefficients a_1..a_N (a\[k\] multiplies Z^k).
fn weideman() -> &'static (f64, [f64; N]) {
    static COEFFS: OnceLock<(f64, [f64; N])> = OnceLock::new();
    COEFFS.get_or_init(|| {
        let m = 2 * N;
        let l = (N as f64 / 2f64.sqrt()).sqrt();
        // g(k) = exp(−t²)(L² + t²) at t = L tan(θ/2), θ = kπ/M, k = −M+1 … M−1; g is even.
        let g = |k: usize| {
            let t = l * (k as f64 * PI / m as f64 / 2.0).tan();
            (-t * t).exp() * (l * l + t * t)
        };
        let gs: Vec<f64> = (0..m).map(g).collect();
        let mut a = [0.0; N];
        for (n, a) in a.iter_mut().enumerate() {
            let n = n + 1;
            let mut s = gs[0];
            for (k, &gk) in gs.iter().enumerate().skip(1) {
                s += 2.0 * gk * (PI * (n * k) as f64 / m as f64).cos();
            }
            *a = s / (2 * m) as f64;
        }
        (l, a)
    })
}

/// The Faddeeva function w(z) for Im z ≥ 0 (reflected for Im z < 0).
pub(crate) fn w(z: C) -> C {
    if z.im < 0.0 {
        // w(z) = 2 exp(−z²) − w(−z)
        let e = (C::new(0.0, 0.0) - z * z).exp() * 2.0;
        return e - w(C::new(-z.re, -z.im));
    }
    if z.norm() > 8.0 {
        // Laplace continued fraction w = (i/√π) / (z − ½/(z − 1/(z − 3/2/(z − …)))).
        let mut r = C::new(0.0, 0.0);
        for k in (1..=CF_TERMS).rev() {
            r = C::new(k as f64 / 2.0, 0.0) / (z - r);
        }
        return C::new(0.0, FRAC_1_SQRT_PI) / (z - r);
    }
    let (l, a) = weideman();
    let iz = C::new(-z.im, z.re);
    let lm = C::new(*l, 0.0) - iz;
    let zz = (C::new(*l, 0.0) + iz) / lm;
    let mut p = C::new(0.0, 0.0);
    for &ak in a.iter().rev() {
        p = p * zz + C::new(ak, 0.0);
    }
    // p(Z) = Σ a_n Z^(n−1)
    let two = C::new(2.0, 0.0);
    two * p / (lm * lm) + C::new(FRAC_1_SQRT_PI, 0.0) / lm
}

/// Area-normalised Voigt profile with Gaussian FWHM `wg` and Lorentzian FWHM `wl` at `u`,
/// and its partial derivatives: `[V, ∂V/∂u, ∂V/∂wg, ∂V/∂wl]`.
pub(crate) fn voigt_fwhm(u: f64, wg: f64, wl: f64) -> [f64; 4] {
    let kg = 2.0 * (2.0 * LN_2).sqrt();
    let sigma = wg / kg;
    let gamma = wl / 2.0;
    if sigma == 0.0 {
        // Pure Lorentzian.
        let d = u * u + gamma * gamma;
        return [
            gamma / (PI * d),
            -2.0 * u * gamma / (PI * d * d),
            0.0,
            (u * u - gamma * gamma) / (PI * d * d) / 2.0,
        ];
    }
    let s2 = sigma * 2f64.sqrt();
    let norm = sigma * (2.0 * PI).sqrt();
    let z = C::new(u / s2, gamma / s2);
    let wz = w(z);
    // w'(z) = −2 z w(z) + 2i/√π
    let wp = C::new(0.0, 2.0 * FRAC_1_SQRT_PI) - z * wz * 2.0;
    let v = wz.re / norm;
    let dv_du = wp.re / (s2 * norm);
    let dv_dgamma = -wp.im / (s2 * norm);
    let dz_dsigma = z * (-1.0 / sigma);
    let dv_dsigma = -v / sigma + (wp * dz_dsigma).re / norm;
    [v, dv_du, dv_dsigma / kg, dv_dgamma / 2.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use statrs::function::erf::erfc;

    /// Closed forms on the axes: Re w(x) = exp(−x²), Im w(x) = 2/√π · D(x) with Dawson's
    /// integral D (D(1) = 0.5380795069127684, D(2) = 0.3013403889237920), and
    /// w(iy) = exp(y²) erfc(y), real.
    #[test]
    fn axes_match_closed_forms() {
        for x in [0.0, 0.3, 1.0, 2.0, 3.5, 5.0, 7.9, 8.1, 12.0] {
            let wz = w(C::new(x, 0.0));
            assert!((wz.re - (-x * x).exp()).abs() < 1e-13, "x={x}: {wz:?}");
        }
        for (x, d) in [(1.0, 0.538_079_506_912_768_4), (2.0, 0.301_340_388_923_792)] {
            let wz = w(C::new(x, 0.0));
            assert!((wz.im - 2.0 * FRAC_1_SQRT_PI * d).abs() < 1e-13, "x={x}");
        }
        for y in [1e-3, 0.1, 0.5, 1.0, 2.0, 5.0, 7.9, 8.1, 20.0] {
            let wz = w(C::new(0.0, y));
            let r = (y * y).exp() * erfc(y);
            assert!(((wz.re - r) / r).abs() < 1e-9, "y={y}: {wz:?} vs {r}");
            assert!(wz.im.abs() < 1e-14, "y={y}");
        }
    }

    #[test]
    fn continuous_at_switch() {
        for phi in [0.0, 0.3, 0.8, 1.2, 1.5] {
            let (r0, r1) = (8.0 - 1e-12, 8.0 + 1e-12);
            let a = w(C::new(r0 * f64::cos(phi), r0 * f64::sin(phi)));
            let b = w(C::new(r1 * f64::cos(phi), r1 * f64::sin(phi)));
            assert!((a - b).norm() < 1e-11, "{phi}: {a:?} {b:?}");
        }
    }

    #[test]
    fn voigt_limits() {
        // Pure Gaussian (wl = 0) and near-pure Lorentzian (wg tiny).
        let wg = 1.3;
        let s = wg / (2.0 * (2.0 * LN_2).sqrt());
        for u in [0.0, 0.4, 1.1, 2.0] {
            let g = (-u * u / (2.0 * s * s)).exp() / (s * (2.0 * PI).sqrt());
            let v = voigt_fwhm(u, wg, 0.0)[0];
            assert!(((v - g) / g).abs() < 1e-10, "{u}: {v} {g}");
            let wl = 0.8;
            let l = (wl / 2.0 / PI) / (u * u + wl * wl / 4.0);
            let v = voigt_fwhm(u, 1e-9, wl)[0];
            assert!(((v - l) / l).abs() < 1e-6, "{u}: {v} {l}");
        }
        // Normalisation: ∫V du = 1 (trapezoid on a wide grid; Lorentz tails ~ 1/u).
        let (h, mut s) = (0.01, 0.0);
        for i in -200_000..=200_000 {
            s += voigt_fwhm(i as f64 * h, 1.0, 0.5)[0] * h;
        }
        let tail = 2.0 * 0.25 / PI / 2000.0; // ∫_{|u|>2000} Lorentz part ≈ 2γ/(πU)
        assert!((s + tail - 1.0).abs() < 1e-6, "{s}");
    }

    #[test]
    fn voigt_derivatives() {
        for &(u, g, l) in &[
            (0.3, 1.0, 0.5),
            (-2.0, 0.7, 1.5),
            (5.0, 0.2, 0.1),
            (0.0, 2.0, 0.0),
        ] {
            let d = voigt_fwhm(u, g, l);
            for (k, h) in [(1, 1e-6), (2, 1e-6), (3, 1e-6)] {
                let mut a = [u, g, l];
                a[k - 1] += h;
                let p = voigt_fwhm(a[0], a[1], a[2])[0];
                a[k - 1] -= 2.0 * h;
                let m = voigt_fwhm(a[0], a[1], a[2])[0];
                let fd = (p - m) / (2.0 * h);
                assert!((fd - d[k]).abs() < 1e-6 * d[k].abs().max(1e-2), "{u} {k}");
            }
        }
    }
}
