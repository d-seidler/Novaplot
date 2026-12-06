//! Crystallite size and microstrain from peak broadening.
//!
//! Scherrer equation, instrument-broadening correction, the Caglioti resolution function,
//! the Williamson–Hall plot and the size–strain plot. Breadths are in degrees 2θ in the API
//! and converted to radians internally; sizes are in nm, strain is the dimensionless
//! microstrain ε (Williamson–Hall convention, strain breadth `β = 4 ε tan θ`).
//!
//! References: Klug & Alexander, *X-Ray Diffraction Procedures*, 2nd ed. (1974), ch. 9;
//! Langford, J. Appl. Cryst. 11, 10 (1978); Williamson & Hall, Acta Metall. 1, 22 (1953);
//! Caglioti, Paoletti & Ricci, Nucl. Instrum. 3, 223 (1958); de Keijser et al.,
//! J. Appl. Cryst. 15, 308 (1982).

use std::f64::consts::{LN_2, PI};

/// Crystallite size in nm from the Scherrer equation `τ = K λ / (β cos θ)`.
///
/// `fwhm_deg` is the sample breadth β in degrees 2θ (instrument broadening removed, see
/// [`correct_breadth`]; FWHM or integral breadth, with the matching `k`), `two_theta_deg`
/// the peak position, `lambda` the wavelength in Å and `k` the shape factor (0.9 for the
/// FWHM of spherical crystallites, 0.94 for cubes, 1.0 with the integral breadth). NaN if
/// a width or the wavelength is not positive or 2θ is outside (0°, 180°).
pub fn scherrer(fwhm_deg: f64, two_theta_deg: f64, lambda: f64, k: f64) -> f64 {
    if !(fwhm_deg > 0.0 && lambda > 0.0 && two_theta_deg > 0.0 && two_theta_deg < 180.0) {
        return f64::NAN;
    }
    let cos_t = (two_theta_deg.to_radians() / 2.0).cos();
    k * lambda / (fwhm_deg.to_radians() * cos_t) / 10.0
}

/// How the instrument and sample profiles combine, for [`correct_breadth`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Broadening {
    /// Gaussian profiles: breadths add in quadrature, `β = √(B² − b²)`.
    Gaussian,
    /// Lorentzian (Cauchy) profiles: breadths add linearly, `β = B − b`.
    Lorentzian,
    /// Voigt-like profiles, parabolic approximation `β = B − b²/B` (de Keijser et al. 1982,
    /// as used in the Halder–Wagner method); between the two other cases.
    #[default]
    Voigt,
}

/// Sample breadth from the measured breadth `measured` (B) and the instrument breadth
/// `instrument` (b) of the same peak, both in the same unit (e.g. degrees 2θ), for the
/// given profile shape (see [`Broadening`]).
///
/// Errors if `measured` is not positive, `instrument` is negative, or the peak is not wider
/// than the instrument (`B ≤ b`).
pub fn correct_breadth(measured: f64, instrument: f64, kind: Broadening) -> Result<f64, String> {
    if !(measured > 0.0 && measured.is_finite()) {
        return Err(format!("measured breadth {measured} is not positive"));
    }
    if !(instrument >= 0.0 && instrument.is_finite()) {
        return Err(format!("instrument breadth {instrument} is negative"));
    }
    if measured <= instrument {
        return Err(format!(
            "measured breadth {measured} is not larger than the instrument breadth {instrument}"
        ));
    }
    Ok(match kind {
        Broadening::Gaussian => (measured * measured - instrument * instrument).sqrt(),
        Broadening::Lorentzian => measured - instrument,
        Broadening::Voigt => measured - instrument * instrument / measured,
    })
}

/// The Caglioti instrument resolution function
/// `FWHM² = U tan²θ + V tan θ + W` (FWHM in degrees 2θ, U, V, W in deg²).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caglioti {
    /// Coefficient of tan²θ (deg²).
    pub u: f64,
    /// Coefficient of tan θ (deg², usually negative).
    pub v: f64,
    /// Constant term (deg²).
    pub w: f64,
}

impl Caglioti {
    /// Instrument FWHM in degrees at `two_theta` (degrees); `None` if 2θ is outside
    /// (0°, 180°) or the polynomial is negative there.
    pub fn fwhm_at(&self, two_theta: f64) -> Option<f64> {
        if !(two_theta > 0.0 && two_theta < 180.0) {
            return None;
        }
        let t = (two_theta.to_radians() / 2.0).tan();
        let f2 = self.u * t * t + self.v * t + self.w;
        (f2 >= 0.0 && f2.is_finite()).then(|| f2.sqrt())
    }
}

/// Result of a [`williamson_hall`] or [`size_strain_plot`] analysis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhResult {
    /// Crystallite size in nm; infinite if the fit shows no size broadening (intercept,
    /// resp. slope for the size–strain plot, not positive).
    pub size_nm: f64,
    /// Microstrain ε (dimensionless, strain breadth `4 ε tan θ`); 0 if the fit shows no
    /// strain broadening (size–strain plot with a negative intercept); may be negative in
    /// a Williamson–Hall fit, which indicates a poor model.
    pub strain: f64,
    /// Intercept of the fitted line.
    pub intercept: f64,
    /// Slope of the fitted line.
    pub slope: f64,
    /// Coefficient of determination R² of the line fit.
    pub r2: f64,
    /// Standard error of `size_nm` (propagated from the line fit); NaN with two points.
    pub se_size: f64,
    /// Standard error of `strain`; NaN with two points.
    pub se_strain: f64,
}

/// An ordinary least-squares line `y = intercept + slope x`.
struct Line {
    slope: f64,
    intercept: f64,
    r2: f64,
    se_slope: f64,
    se_intercept: f64,
}

fn fit_line(x: &[f64], y: &[f64]) -> Result<Line, String> {
    let n = x.len() as f64;
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (&a, &b) in x.iter().zip(y) {
        sxx += (a - mx) * (a - mx);
        sxy += (a - mx) * (b - my);
        syy += (b - my) * (b - my);
    }
    if sxx.is_nan() || sxx <= 0.0 {
        return Err("all peaks are at the same angle".into());
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let ss_res: f64 = x
        .iter()
        .zip(y)
        .map(|(&a, &b)| (b - intercept - slope * a).powi(2))
        .sum();
    let r2 = if syy > 0.0 { 1.0 - ss_res / syy } else { 1.0 };
    let (se_slope, se_intercept) = if x.len() > 2 {
        let s2 = ss_res / (n - 2.0);
        ((s2 / sxx).sqrt(), (s2 * (1.0 / n + mx * mx / sxx)).sqrt())
    } else {
        (f64::NAN, f64::NAN)
    };
    Ok(Line {
        slope,
        intercept,
        r2,
        se_slope,
        se_intercept,
    })
}

/// Checks the inputs of a size–strain analysis and returns `(θ in rad, β in rad)` per peak.
fn breadths(points: &[(f64, f64)], lambda: f64, k: f64) -> Result<Vec<(f64, f64)>, String> {
    if points.len() < 2 {
        return Err(format!(
            "at least 2 peaks are needed, {} given",
            points.len()
        ));
    }
    if !(lambda > 0.0 && k > 0.0) {
        return Err("the wavelength and the shape factor must be positive".into());
    }
    points
        .iter()
        .map(|&(tt, b)| {
            if !(tt > 0.0 && tt < 180.0) {
                Err(format!("peak position 2θ = {tt}° is outside (0°, 180°)"))
            } else if !(b > 0.0 && b.is_finite()) {
                Err(format!("breadth {b}° at 2θ = {tt}° is not positive"))
            } else {
                Ok((tt.to_radians() / 2.0, b.to_radians()))
            }
        })
        .collect()
}

/// Williamson–Hall analysis: fits `β cos θ = K λ / D + 4 ε sin θ` (β in radians) by
/// ordinary least squares to `y = β cos θ` against `x = 4 sin θ`.
///
/// `points` are `(2θ, β)` in degrees, β the sample breadth with the instrument broadening
/// removed; `lambda` in Å; `k` the shape factor. Size `D = K λ / intercept`, strain
/// `ε = slope`. The model assumes Lorentzian size and strain broadening (breadths add).
/// Errors with fewer than 2 peaks, invalid values or all peaks at one angle.
pub fn williamson_hall(points: &[(f64, f64)], lambda: f64, k: f64) -> Result<WhResult, String> {
    let tb = breadths(points, lambda, k)?;
    let x: Vec<f64> = tb.iter().map(|&(t, _)| 4.0 * t.sin()).collect();
    let y: Vec<f64> = tb.iter().map(|&(t, b)| b * t.cos()).collect();
    let line = fit_line(&x, &y)?;
    let (size_nm, se_size) = if line.intercept > 0.0 {
        let d = k * lambda / line.intercept / 10.0;
        (d, d * line.se_intercept / line.intercept)
    } else {
        (f64::INFINITY, f64::NAN)
    };
    Ok(WhResult {
        size_nm,
        strain: line.slope,
        intercept: line.intercept,
        slope: line.slope,
        r2: line.r2,
        se_size,
        se_strain: line.se_slope,
    })
}

/// Size–strain plot (Klug & Alexander 1974, §9-1; Langford 1978): fits
/// `(d β* )² = (K / D) · d² β* + (η / 2)²` with the reciprocal breadth `β* = β cos θ / λ`
/// (Å⁻¹, β in radians) and the lattice spacing d (Å), i.e. `y = (d β cos θ / λ)²` against
/// `x = d² β cos θ / λ`.
///
/// It assumes Lorentzian size broadening and Gaussian strain broadening and weights the
/// low-angle peaks more than [`williamson_hall`]. Size `D = K / slope`; the apparent strain
/// `η = 2 √intercept` is the Stokes–Wilson strain `η = 4 ε`, so the reported
/// `strain = ε = √intercept / 2` is comparable with the Williamson–Hall ε. Inputs and
/// errors as for [`williamson_hall`].
pub fn size_strain_plot(points: &[(f64, f64)], lambda: f64, k: f64) -> Result<WhResult, String> {
    let tb = breadths(points, lambda, k)?;
    let mut x = Vec::with_capacity(tb.len());
    let mut y = Vec::with_capacity(tb.len());
    for &(t, b) in &tb {
        let d = lambda / (2.0 * t.sin());
        let bs = b * t.cos() / lambda;
        x.push(d * d * bs);
        y.push((d * bs).powi(2));
    }
    let line = fit_line(&x, &y)?;
    let (size_nm, se_size) = if line.slope > 0.0 {
        let d = k / line.slope / 10.0;
        (d, d * line.se_slope / line.slope)
    } else {
        (f64::INFINITY, f64::NAN)
    };
    let (strain, se_strain) = if line.intercept > 0.0 {
        let e = line.intercept.sqrt() / 2.0;
        (e, line.se_intercept / (8.0 * e))
    } else {
        (0.0, f64::NAN)
    };
    Ok(WhResult {
        size_nm,
        strain,
        intercept: line.intercept,
        slope: line.slope,
        r2: line.r2,
        se_size,
        se_strain,
    })
}

/// Integral breadth `area / height` of a peak (in the unit of x); `None` if the height is
/// zero or a value is not finite.
pub fn integral_breadth(area: f64, height: f64) -> Option<f64> {
    let b = area / height;
    (height != 0.0 && b.is_finite()).then_some(b)
}

/// Integral breadth of a pseudo-Voigt profile with full width at half maximum `fwhm` and
/// Lorentzian fraction `eta` (0 = Gaussian, 1 = Lorentzian):
/// `β = η · (π/2) · FWHM + (1 − η) · (½√(π / ln 2)) · FWHM`.
pub fn pseudo_voigt_integral_breadth(fwhm: f64, eta: f64) -> f64 {
    let lorentz = PI / 2.0;
    let gauss = 0.5 * (PI / LN_2).sqrt();
    fwhm * (eta * lorentz + (1.0 - eta) * gauss)
}
