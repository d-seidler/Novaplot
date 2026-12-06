//! Bragg's law and lattice geometry: d-spacing, scattering vector, lattice parameters.
//!
//! Bragg's law `λ = 2 d sin θ` with θ half the scattering angle 2θ. Angles are in degrees,
//! lengths in Å, q in Å⁻¹.

use std::f64::consts::PI;

/// `sin θ` for a scattering angle `two_theta_deg` in (0°, 180°], or `None`.
fn sin_theta(two_theta_deg: f64) -> Option<f64> {
    (two_theta_deg > 0.0 && two_theta_deg <= 180.0)
        .then(|| (two_theta_deg.to_radians() / 2.0).sin())
}

/// Lattice spacing `d = λ / (2 sin θ)` in Å of a reflection at `two_theta_deg` for the
/// wavelength `lambda` (Å).
///
/// NaN if 2θ is outside (0°, 180°] or `lambda` is not positive.
pub fn d_spacing(two_theta_deg: f64, lambda: f64) -> f64 {
    match sin_theta(two_theta_deg) {
        Some(s) if lambda > 0.0 => lambda / (2.0 * s),
        _ => f64::NAN,
    }
}

/// Bragg angle θ in degrees of the spacing `d` (Å) for the wavelength `lambda` (Å).
///
/// `None` if the reflection cannot be reached (`λ / 2d > 1`) or an input is not positive.
pub fn bragg_theta(d: f64, lambda: f64) -> Option<f64> {
    if !(d > 0.0 && lambda > 0.0) {
        return None;
    }
    let s = lambda / (2.0 * d);
    (s <= 1.0).then(|| s.asin().to_degrees())
}

/// Scattering angle 2θ in degrees of the spacing `d` (Å) for the wavelength `lambda` (Å);
/// `None` if the reflection cannot be reached (see [`bragg_theta`]).
pub fn two_theta(d: f64, lambda: f64) -> Option<f64> {
    bragg_theta(d, lambda).map(|t| 2.0 * t)
}

/// Magnitude of the scattering vector `q = 4π sin θ / λ` in Å⁻¹ (equal to `2π / d`).
///
/// NaN if 2θ is outside (0°, 180°] or `lambda` is not positive.
pub fn q_from_two_theta(two_theta_deg: f64, lambda: f64) -> f64 {
    match sin_theta(two_theta_deg) {
        Some(s) if lambda > 0.0 => 4.0 * PI * s / lambda,
        _ => f64::NAN,
    }
}

/// Scattering angle 2θ in degrees for the scattering vector `q` (Å⁻¹), the inverse of
/// [`q_from_two_theta`]; `None` if `q λ / 4π > 1` or an input is not positive.
pub fn two_theta_from_q(q: f64, lambda: f64) -> Option<f64> {
    if !(q > 0.0 && lambda > 0.0) {
        return None;
    }
    let s = q * lambda / (4.0 * PI);
    (s <= 1.0).then(|| 2.0 * s.asin().to_degrees())
}

/// Lattice parameter c (Å) of a hexagonal crystal from the spacing `d` of a (00l)
/// reflection: `c = l d`. For example AlN or GaN (0002): `c = 2 d`.
pub fn hexagonal_c(d: f64, l: i32) -> f64 {
    d * f64::from(l.abs())
}

/// Lattice parameter a (Å) of a hexagonal crystal from the spacing `d` of the (hkl)
/// reflection and a known c, from
/// `1/d² = 4/3 · (h² + hk + k²)/a² + l²/c²`.
///
/// `None` if `h² + hk + k² = 0` (a (00l) reflection does not depend on a) or the inputs are
/// inconsistent (`l²/c² ≥ 1/d²`).
pub fn hexagonal_a(d: f64, h: i32, k: i32, l: i32, c: f64) -> Option<f64> {
    let (h, k, l) = (f64::from(h), f64::from(k), f64::from(l));
    let m = h * h + h * k + k * k;
    if d.is_nan() || d <= 0.0 || m <= 0.0 {
        return None;
    }
    let lc = if l == 0.0 { 0.0 } else { (l / c).powi(2) };
    let rest = 1.0 / (d * d) - lc;
    (rest > 0.0 && rest.is_finite()).then(|| (4.0 * m / (3.0 * rest)).sqrt())
}

/// Lattice parameter a (Å) of a cubic crystal from the spacing `d` of the (hkl)
/// reflection: `a = d √(h² + k² + l²)`.
pub fn cubic_a(d: f64, h: i32, k: i32, l: i32) -> f64 {
    let (h, k, l) = (f64::from(h), f64::from(k), f64::from(l));
    d * (h * h + k * k + l * l).sqrt()
}

/// Relative lattice strain `(measured − reference) / reference` (dimensionless; multiply
/// by 100 for %). Works for d-spacings and lattice parameters alike. NaN if `reference`
/// is zero.
pub fn strain(measured: f64, reference: f64) -> f64 {
    if reference == 0.0 {
        f64::NAN
    } else {
        (measured - reference) / reference
    }
}

/// Tilt (offset) in degrees of a lattice plane from a coupled scan or rocking curve:
/// `ω_peak − 2θ_peak / 2`. Zero for a symmetric reflection of planes parallel to the
/// surface.
pub fn tilt(omega_peak_deg: f64, two_theta_peak_deg: f64) -> f64 {
    omega_peak_deg - two_theta_peak_deg / 2.0
}
