//! Kinematic intensities for unpolarised radiation in Bragg–Brentano geometry.

use super::Structure;
use crate::xrd::ReferenceLine;
use std::f64::consts::TAU;

/// Reciprocal basis in Cartesian coordinates (without the 2π factor). Construct the
/// direct upper triangular basis, then solve a·q=h, b·q=k, c·q=l.
pub(super) fn reciprocal_basis(lengths: [f64; 3], angles: [f64; 3]) -> Option<[[f64; 3]; 3]> {
    let [a, b, c] = lengths;
    let [alpha, beta, gamma] = angles.map(f64::to_radians);
    let (sg, cg) = gamma.sin_cos();
    let cx = beta.cos();
    let cy = (alpha.cos() - cx * cg) / sg;
    let cz = (1. - cx * cx - cy * cy).sqrt();
    let reciprocal = [
        [1. / a, -cg / (a * sg), (cg * cy / sg - cx) / (a * cz)],
        [0., 1. / (b * sg), -cy / (b * sg * cz)],
        [0., 0., 1. / (c * cz)],
    ];
    reciprocal
        .iter()
        .flatten()
        .all(|v| v.is_finite())
        .then_some(reciprocal)
}

/// Calculate lines in the inclusive 2θ range (degrees) for λ in Å, sorted by increasing
/// 2θ. The strongest line in the range has intensity 100. Returns an empty list for an
/// invalid or impractically large calculation; [`try_powder_pattern`] reports the reason.
pub fn powder_pattern(
    structure: &Structure,
    lambda: f64,
    two_theta_range: (f64, f64),
) -> Vec<ReferenceLine> {
    try_powder_pattern(structure, lambda, two_theta_range).unwrap_or_default()
}

/// Checked version of [`powder_pattern`]. The forward and exact backscattering directions,
/// where the Lorentz–polarisation correction is singular, are excluded.
pub fn try_powder_pattern(
    s: &Structure,
    lambda: f64,
    range: (f64, f64),
) -> Result<Vec<ReferenceLine>, String> {
    if !lambda.is_finite()
        || lambda <= 0.
        || !range.0.is_finite()
        || !range.1.is_finite()
        || range.1 < range.0
    {
        return Err("invalid powder wavelength or 2θ range".into());
    }
    let q = |angle: f64| 2. * (angle.clamp(0., 180.).to_radians() / 2.).sin() / lambda;
    let (qmin, qmax) = (q(range.0), q(range.1));
    // Include all equivalent reflections at an endpoint despite the round trip through θ.
    let roundoff = 32. * f64::EPSILON;
    let q2_range = qmin.powi(2) * (1. - roundoff)..=qmax.powi(2) * (1. + roundoff);
    // Cauchy–Schwarz: |h| = |a·q| ≤ a/d, including oblique cells.
    let bounds = s.lengths.map(|a| (a * qmax + 1e-10).floor());
    if bounds.iter().map(|n| 2. * n + 1.).product::<f64>() > 8_000_000. {
        return Err("too many candidate powder reflections; narrow the 2θ range or check the CIF cell and wavelength".into());
    }
    let [nh, nk, nl] = bounds.map(|n| n as i32);
    let [astar, bstar, cstar] = reciprocal_basis(s.lengths, s.angles).ok_or("invalid CIF cell")?;
    let mut peaks = Vec::new();
    for h in 0..=nh {
        for k in -nk..=nk {
            for l in -nl..=nl {
                // Friedel partners have identical intensities for real scattering factors.
                if h == 0 && (k < 0 || (k == 0 && l <= 0)) {
                    continue;
                }
                let [hf, kf, lf] = [h, k, l].map(f64::from);
                let q2: f64 = (0..3)
                    .map(|j| (hf * astar[j] + kf * bstar[j] + lf * cstar[j]).powi(2))
                    .sum();
                if !q2_range.contains(&q2) {
                    continue;
                }
                let sin2 = lambda * lambda * q2 / 4.;
                if sin2 <= 0. || sin2 >= 1. - roundoff {
                    continue;
                }
                let s2 = q2 / 4.;
                let (mut real, mut imag, mut total) = (0., 0., 0.);
                for site in &s.sites {
                    let f = site.factor.at(s2) * site.occupancy * (-site.b_iso * s2).exp();
                    total += f.abs() * site.positions.len() as f64;
                    for &[x, y, z] in &site.positions {
                        let (sin, cos) = (TAU * (hf * x + kf * y + lf * z)).sin_cos();
                        real += f * cos;
                        imag += f * sin;
                    }
                }
                let f2 = real * real + imag * imag;
                if f2 <= 1e-20 * total * total {
                    continue;
                }
                let lp = (1. + (1. - 2. * sin2).powi(2)) / (sin2 * (1. - sin2).sqrt());
                let intensity = 2. * f2 * lp;
                if !intensity.is_finite() {
                    return Err(
                        "non-finite powder intensity; check the CIF displacement factors".into(),
                    );
                }
                peaks.push((q2, (h, k, l), intensity));
            }
        }
    }
    // Sum every signed reflection at a powder position. This counts multiplicity even
    // for special hkl and superposes accidentally coincident families.
    peaks.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut lines = vec![];
    let mut peaks = peaks.into_iter().peekable();
    while let Some((q2, mut hkl, mut intensity)) = peaks.next() {
        while let Some((_, indices, i)) = peaks.next_if(|p| p.0 - q2 <= 1e-10 * q2) {
            // Prefer a conventional nonnegative label, e.g. hexagonal (110)
            // over the symmetry-equivalent (2 -1 0).
            let rank = |(h, k, l)| (k >= 0 && l >= 0, h, k, l);
            if rank(indices) > rank(hkl) {
                hkl = indices;
            }
            intensity += i;
        }
        lines.push(ReferenceLine {
            d: 1. / q2.sqrt(),
            hkl: Some(hkl),
            intensity,
            phase: s.phase.clone(),
        });
    }
    let strongest = lines.iter().map(|p| p.intensity).fold(0., f64::max);
    for line in &mut lines {
        line.intensity = 100. * (line.intensity / strongest);
    }
    Ok(lines)
}
