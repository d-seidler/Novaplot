//! X-ray diffraction analysis (PK-07): the numerics behind the Analysis › Diffraction tools.
//!
//! Pure functions without session or UI state:
//!
//! - [`bragg`]: Bragg's law, d-spacing, scattering vector q, lattice parameters, strain, tilt.
//! - [`wavelength`]: characteristic anode wavelengths and reading them from file metadata.
//! - [`kalpha2`]: Rachinger stripping of the Kα2 component.
//! - [`size_strain`]: Scherrer, instrument correction, Caglioti, Williamson–Hall and the
//!   size–strain plot.
//! - [`rocking`]: rocking-curve metrics and dislocation densities.
//! - [`reference`]: reference line lists (d, I, hkl) and phase identification by 2θ.
//! - [`cif`]: crystal structures and calculated powder diffraction patterns.
//! - [`peak_table`]: one row of an XRD peak table from fitted peak parameters.
//!
//! Conventions: angles (2θ, ω, θ, FWHM, integral breadth) are in **degrees** unless a name
//! says `rad`; wavelengths, d-spacings and lattice parameters are in **Å**; crystallite
//! sizes are in **nm**; q is in Å⁻¹. Impossible inputs (sin θ > 1, non-positive widths, too
//! few points) give `None`, `Err` or NaN as documented; no function panics on user data.
//!
//! Finding and fitting the peaks is done by [`crate::peaks`] and [`crate::fit`].

pub mod bragg;
pub mod cif;
pub mod kalpha2;
pub mod peak_table;
pub mod pole;
pub mod reference;
pub mod rocking;
pub mod size_strain;
pub mod wavelength;

pub use bragg::{
    bragg_theta, cubic_a, d_spacing, hexagonal_a, hexagonal_c, q_from_two_theta, strain, tilt,
    two_theta, two_theta_from_q,
};
pub use cif::{Structure, powder_pattern, read_cif, try_powder_pattern};
pub use kalpha2::strip_kalpha2;
pub use peak_table::{PeakRow, peak_row};
pub use reference::{
    ReferenceLine, identify, lines_at, read_reference_csv, read_reference_csv_with,
};
pub use rocking::{
    RockingMetrics, arcsec_to_rad, deg_to_arcsec, edge_density, rocking_metrics, screw_density,
};
pub use size_strain::{
    Broadening, Caglioti, WhResult, correct_breadth, integral_breadth,
    pseudo_voigt_integral_breadth, scherrer, size_strain_plot, williamson_hall,
};
pub use wavelength::{Anode, Wavelengths, wavelength_from_metadata};
