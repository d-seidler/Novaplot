//! Rocking curves (ω scans): width, tilt and threading-dislocation densities.
//!
//! The dislocation density from the rocking-curve breadth follows Dunn & Koch,
//! Acta Metall. 5, 548 (1957), as applied to GaN by Metzger et al., Phil. Mag. A 77, 1013
//! (1998): `N = β² / (4.35 b²)`, with β the rocking-curve breadth in radians and b the
//! length of the Burgers vector. With b in Å the density is returned in cm⁻².
//!
//! For wurtzite (0001) films the screw (and mixed) dislocations, Burgers vector `c`,
//! broaden the symmetric reflections such as (0002) (tilt), and the edge dislocations,
//! Burgers vector `a`, broaden the skew-symmetric or in-plane reflections such as (10-12)
//! or (10-10) (twist). Typical Burgers vectors are given as constants.

/// Burgers vector of screw dislocations in GaN, b = c = 5.185 Å.
pub const GAN_B_SCREW: f64 = 5.185;
/// Burgers vector of edge dislocations in GaN, b = a = 3.189 Å.
pub const GAN_B_EDGE: f64 = 3.189;
/// Burgers vector of screw dislocations in AlN, b = c = 4.982 Å.
pub const ALN_B_SCREW: f64 = 4.982;
/// Burgers vector of edge dislocations in AlN, b = a = 3.112 Å.
pub const ALN_B_EDGE: f64 = 3.112;

/// Width, centre and tilt of a rocking curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockingMetrics {
    /// Full width at half maximum in degrees ω.
    pub fwhm_deg: f64,
    /// Full width at half maximum in arcseconds.
    pub fwhm_arcsec: f64,
    /// Peak centre ω in degrees.
    pub centre_deg: f64,
    /// Tilt of the lattice planes, `ω_centre − 2θ/2`, in degrees.
    pub tilt_deg: f64,
}

/// Converts degrees to arcseconds (× 3600).
pub fn deg_to_arcsec(deg: f64) -> f64 {
    deg * 3600.0
}

/// Converts arcseconds to radians.
pub fn arcsec_to_rad(arcsec: f64) -> f64 {
    (arcsec / 3600.0).to_radians()
}

/// Rocking-curve metrics from a fitted or measured FWHM (degrees ω), the peak centre
/// `centre_deg` (ω, degrees) and the detector position `two_theta_deg` of the reflection.
///
/// Errors if the FWHM is not positive or a value is not finite.
pub fn rocking_metrics(
    fwhm_deg: f64,
    centre_deg: f64,
    two_theta_deg: f64,
) -> Result<RockingMetrics, String> {
    if !(fwhm_deg > 0.0 && fwhm_deg.is_finite()) {
        return Err(format!("rocking-curve FWHM {fwhm_deg}° is not positive"));
    }
    if !(centre_deg.is_finite() && two_theta_deg.is_finite()) {
        return Err("the peak centre and 2θ must be finite".into());
    }
    Ok(RockingMetrics {
        fwhm_deg,
        fwhm_arcsec: deg_to_arcsec(fwhm_deg),
        centre_deg,
        tilt_deg: super::tilt(centre_deg, two_theta_deg),
    })
}

/// `β² / (4.35 b²)` in cm⁻² with β in rad and b in Å (1 Å = 10⁻⁸ cm); NaN for invalid input.
fn density(beta_rad: f64, b_angstrom: f64) -> f64 {
    if !(beta_rad >= 0.0 && b_angstrom > 0.0) {
        return f64::NAN;
    }
    let b_cm = b_angstrom * 1e-8;
    beta_rad * beta_rad / (4.35 * b_cm * b_cm)
}

/// Screw-dislocation density in cm⁻² from the breadth `beta_rad` (radians) of a symmetric
/// rocking curve such as (0002): `N_s = β² / (4.35 b²)`, b the Burgers vector in Å (c,
/// e.g. [`GAN_B_SCREW`]). NaN if β is negative or b is not positive.
pub fn screw_density(beta_rad: f64, b_angstrom: f64) -> f64 {
    density(beta_rad, b_angstrom)
}

/// Edge-dislocation density in cm⁻² from the twist breadth `beta_rad` (radians) of a
/// skew-symmetric or in-plane rocking curve such as (10-12) or (10-10):
/// `N_e = β² / (4.35 b²)`, b the Burgers vector in Å (a, e.g. [`GAN_B_EDGE`]). NaN if β is
/// negative or b is not positive.
pub fn edge_density(beta_rad: f64, b_angstrom: f64) -> f64 {
    density(beta_rad, b_angstrom)
}
