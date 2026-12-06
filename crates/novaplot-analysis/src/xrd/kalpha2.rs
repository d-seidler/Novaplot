//! Kα2 stripping by the Rachinger method.
//!
//! Rachinger, J. Sci. Instrum. 25, 254 (1948). The measured pattern is the sum of the Kα1
//! pattern `I₁(2θ)` and a Kα2 copy of it, scaled by `R = I(Kα2)/I(Kα1)` and shifted to the
//! angle where the same lattice spacing diffracts Kα2:
//!
//! `I(2θ) = I₁(2θ) + R · I₁(2θ₁)` with `sin θ₁ = (λ₁/λ₂) sin θ`.
//!
//! Since `2θ₁ < 2θ`, `I₁` is computed point by point from low to high angle:
//! `I₁(2θ) = I(2θ) − R · I₁(2θ₁)`, where `I₁(2θ₁)` is interpolated linearly between the
//! already corrected points. When `2θ₁` falls between the previous point and the current
//! one (shift smaller than the step), the interpolation involves the unknown current value
//! and the linear equation is solved for it. Points whose `2θ₁` lies below the first point
//! are left unchanged. The method assumes that the Kα1 and Kα2 profiles have the same shape;
//! noise at high angle is amplified slightly.

use super::Wavelengths;

/// Removes the Kα2 component from a diffraction pattern (Rachinger, see the module
/// documentation) and returns the Kα1 intensities.
///
/// `two_theta` (degrees, in (0°, 180°)) must be strictly monotonic and may be unevenly
/// spaced; descending data is handled. If the lengths differ, there are fewer than two
/// points, 2θ is not strictly monotonic or out of range, or `w` has no Kα2 (`ka2_ratio ≤ 0`
/// or `ka2 ≤ ka1`), the intensities are returned unchanged.
pub fn strip_kalpha2(two_theta: &[f64], intensity: &[f64], w: &Wavelengths) -> Vec<f64> {
    let n = two_theta.len();
    let usable = n == intensity.len()
        && n >= 2
        && w.ka2_ratio > 0.0
        && w.ka2_ratio.is_finite()
        && w.ka1 > 0.0
        && w.ka2 > w.ka1
        && w.ka2.is_finite()
        && two_theta.iter().all(|&x| x > 0.0 && x < 180.0);
    if !usable {
        return intensity.to_vec();
    }
    if two_theta.windows(2).all(|p| p[1] < p[0]) {
        let x: Vec<f64> = two_theta.iter().rev().copied().collect();
        let y: Vec<f64> = intensity.iter().rev().copied().collect();
        let mut out = strip_kalpha2(&x, &y, w);
        out.reverse();
        return out;
    }
    if !two_theta.windows(2).all(|p| p[1] > p[0]) {
        return intensity.to_vec();
    }
    let (x, y, r) = (two_theta, intensity, w.ka2_ratio);
    let ratio = w.ka1 / w.ka2;
    let mut out = vec![0.0; n];
    let mut j = 0;
    for i in 0..n {
        let x1 = 2.0
            * ((x[i].to_radians() / 2.0).sin() * ratio)
                .asin()
                .to_degrees();
        if x1 < x[0] {
            out[i] = y[i];
            continue;
        }
        while j + 1 < i && x[j + 1] <= x1 {
            j += 1;
        }
        let t = (x1 - x[j]) / (x[j + 1] - x[j]);
        out[i] = if j + 1 < i {
            y[i] - r * ((1.0 - t) * out[j] + t * out[j + 1])
        } else {
            (y[i] - r * (1.0 - t) * out[j]) / (1.0 + r * t)
        };
    }
    out
}
