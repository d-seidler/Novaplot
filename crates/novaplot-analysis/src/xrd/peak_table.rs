//! One row of an XRD peak table, derived from fitted peak parameters.

use super::{d_spacing, integral_breadth};

/// The diffraction quantities of one peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeakRow {
    /// Peak position 2θ in degrees.
    pub two_theta: f64,
    /// Full width at half maximum in degrees 2θ.
    pub fwhm: f64,
    /// Integral breadth `area / height` in degrees 2θ; NaN if the height is zero.
    pub integral_breadth: f64,
    /// Integrated intensity (area).
    pub area: f64,
    /// Peak height.
    pub height: f64,
    /// Lorentzian fraction of a pseudo-Voigt fit (0 = Gaussian, 1 = Lorentzian; NaN if
    /// not fitted).
    pub eta: f64,
    /// Lattice spacing d in Å; NaN if 2θ or λ is invalid.
    pub d: f64,
}

/// Builds a [`PeakRow`] from a fitted peak: position `two_theta` and `fwhm` in degrees,
/// `area`, `height`, Lorentzian fraction `eta` and the wavelength `lambda` (Å) for d.
pub fn peak_row(
    two_theta: f64,
    fwhm: f64,
    area: f64,
    height: f64,
    eta: f64,
    lambda: f64,
) -> PeakRow {
    PeakRow {
        two_theta,
        fwhm,
        integral_breadth: integral_breadth(area, height).unwrap_or(f64::NAN),
        area,
        height,
        eta,
        d: d_spacing(two_theta, lambda),
    }
}
