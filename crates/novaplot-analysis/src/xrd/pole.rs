//! Background, defocusing and azimuthal symmetry corrections for pole figures in degrees.

use std::collections::BTreeMap;

/// Off-peak intensities in the same units as the pole figure.
pub enum Background<'a> {
    /// One value for all rows (zero leaves the background unchanged).
    Constant(f64),
    /// An off-peak measurement at each corresponding row of the pole scan.
    Column(&'a [f64]),
}

/// Relative intensity of a random reference as a function of specimen tilt.
pub enum Defocusing<'a> {
    /// Unit response at all tilts.
    None,
    /// Reference factors sampled at the input χ coordinates. Repeated readings at a tilt
    /// are averaged. Missing tilts are interpolated within the measured range.
    Curve(&'a [f64]),
    /// The response is cos(χ) raised to this nonnegative power, for 0 ≤ χ < 90°.
    Cosine(f64),
}

/// Subtracts off-peak counts, divides by the reference response, then averages measured
/// symmetry equivalents at fixed χ and φ modulo 360°/fold. Repeated measurements of the
/// same direction (including 0° and 360°) give that direction one vote. Returns one intensity per input
/// row. A missing coordinate, intensity, background or usable response leaves a missing
/// result, including after symmetry averaging. Negative corrected intensities are retained.
pub fn correct(
    chi: &[f64],
    phi: &[f64],
    intensity: &[f64],
    background: Background<'_>,
    defocusing: Defocusing<'_>,
    fold: usize,
) -> Result<Vec<f64>, String> {
    let n = intensity.len();
    if chi.len() != n || phi.len() != n || n == 0 {
        return Err("Supply equally long, nonempty χ, φ and intensity columns.".into());
    }
    if fold == 0 {
        return Err("The symmetry fold must be at least one.".into());
    }
    match background {
        Background::Column(v) if v.len() != n => {
            return Err("The off-peak column must match the pole scan row for row.".into());
        }
        Background::Constant(v) if !v.is_finite() => {
            return Err("The constant background must be finite.".into());
        }
        _ => {}
    }
    let curve = match defocusing {
        Defocusing::Curve(v) => {
            if v.len() > n {
                return Err("Place the reference factors alongside their χ coordinates.".into());
            }
            reference_curve(chi, v)?
        }
        Defocusing::Cosine(p) if !p.is_finite() || p < 0.0 => {
            return Err("The cosine exponent must be finite and nonnegative.".into());
        }
        _ => Vec::new(),
    };
    let mut result = Vec::with_capacity(n);
    for (i, &tilt) in chi.iter().enumerate() {
        let bg = match background {
            Background::Constant(v) => v,
            Background::Column(v) => v[i],
        };
        let factor = match defocusing {
            Defocusing::None | Defocusing::Cosine(0.0) => 1.0,
            Defocusing::Curve(_) => response(&curve, tilt),
            Defocusing::Cosine(p) if (0.0..90.0).contains(&tilt) => tilt.to_radians().cos().powf(p),
            Defocusing::Cosine(_) => f64::NAN,
        };
        let value = (intensity[i] - bg) / factor;
        result.push(
            if value.is_finite() && tilt.is_finite() && phi[i].is_finite() && factor > 0.0 {
                value
            } else {
                f64::NAN
            },
        );
    }
    if fold > 1 {
        let period = 360.0 / fold as f64;
        // Quantize the phase in turns of the symmetry sector so round-off at its seam
        // (e.g. φ = -60°) does not separate equivalent directions.
        let key = |i: usize| {
            let phase = phi[i].rem_euclid(period) / period;
            (
                (chi[i] + 0.0).to_bits(),
                (phase * 1e9).round() as u64 % 1_000_000_000,
            )
        };
        let mut directions = BTreeMap::new();
        for (i, &v) in result.iter().enumerate().filter(|(_, v)| v.is_finite()) {
            let azimuth = (phi[i].rem_euclid(360.) * 1e9).round() as u64 % 360_000_000_000;
            let (sum, count) = directions.entry((key(i), azimuth)).or_insert((0.0, 0usize));
            *sum += v;
            *count += 1;
        }
        let mut orbits = BTreeMap::new();
        for ((orbit, _), (sum, count)) in directions {
            let (total, n) = orbits.entry(orbit).or_insert((0.0, 0usize));
            *total += sum / count as f64;
            *n += 1;
        }
        for (i, v) in result.iter_mut().enumerate().filter(|(_, v)| v.is_finite()) {
            let (sum, count) = orbits[&key(i)];
            *v = sum / count as f64;
        }
    }
    Ok(result)
}

fn reference_curve(chi: &[f64], values: &[f64]) -> Result<Vec<(f64, f64)>, String> {
    let mut samples: Vec<_> = chi
        .iter()
        .copied()
        .zip(values.iter().copied())
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect();
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    if samples.is_empty() || samples.iter().any(|&(_, y)| y <= 0.0) {
        return Err(
            "The reference curve needs positive intensity factors at measured tilts.".into(),
        );
    }
    Ok(samples
        .chunk_by(|a, b| a.0 == b.0)
        .map(|ring| {
            (
                ring[0].0,
                ring.iter().map(|p| p.1).sum::<f64>() / ring.len() as f64,
            )
        })
        .collect())
}

fn response(curve: &[(f64, f64)], tilt: f64) -> f64 {
    let i = curve.partition_point(|p| p.0 < tilt);
    match curve.get(i) {
        Some(&(x, y)) if x == tilt => y,
        Some(&(x, y)) if i > 0 => {
            let (lo, a) = curve[i - 1];
            a + (y - a) * ((tilt - lo) / (x - lo))
        }
        _ => f64::NAN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_constant() {
        // Reference: additive count model I_measured = I_signal + I_off.
        let v = correct(
            &[0., 0.],
            &[0., 90.],
            &[3., 11.],
            Background::Constant(5.),
            Defocusing::None,
            1,
        )
        .unwrap();
        assert_eq!(v, [-2., 6.]);
    }

    #[test]
    fn defocusing_by_known_curve_recovers_flat_field() {
        // Analytic reference: B + 20 (1 - χ/100), with B measured off peak.
        let v = correct(
            &[50., 0., 25., 75.],
            &[0.; 4],
            &[12., 23., 16., 5.],
            Background::Column(&[2., 3., 1., 0.]),
            Defocusing::Curve(&[0.5, 1.]),
            1,
        )
        .unwrap();
        assert_eq!(v[..3], [20.; 3]);
        assert!(v[3].is_nan()); // outside the measured reference
    }

    #[test]
    fn cosine_squared_at_sixty_degrees_and_grazing_incidence() {
        // Exact trigonometric reference: cos(60°)² = 1/4 and cos(90°) = 0.
        let v = correct(
            &[60., 90.],
            &[0.; 2],
            &[1.; 2],
            Background::Constant(0.),
            Defocusing::Cosine(2.),
            1,
        )
        .unwrap();
        assert!((v[0] - 4.).abs() < 1e-12 && v[1].is_nan());
    }

    #[test]
    fn six_fold_symmetrisation_reduces_phi_variance() {
        // Discrete cyclic-group average: the six sector offsets sum to zero.
        // The noiseless pattern alternates between 4 and 8, with variance 4.
        let phi: Vec<_> = (0..12).map(|i| (i - 2) as f64 * 30.).collect();
        let noise = [-3., -2., -1., 1., 2., 3.];
        let raw: Vec<_> = (0..12).map(|i| [4., 8.][i % 2] + noise[i / 2]).collect();
        let v = correct(
            &[20.; 12],
            &phi,
            &raw,
            Background::Constant(0.),
            Defocusing::None,
            6,
        )
        .unwrap();
        let variance = |v: &[f64]| v.iter().map(|x| (x - 6.).powi(2)).sum::<f64>() / v.len() as f64;
        assert!(variance(&v) < variance(&raw));
        assert_eq!(variance(&v), 4.);
        assert_eq!(v, [4., 8.].repeat(6));
    }

    #[test]
    fn symmetry_weights_directions_equally_across_the_seam_and_preserves_missing_rows() {
        let phi = [360., 180., 0., 0., 180., 0.];
        let v = correct(
            &[0., 20., 0., 20., 0., 0.],
            &phi,
            &[4., 8., 2., 12., 1., f64::NAN],
            Background::Constant(0.),
            Defocusing::None,
            2,
        )
        .unwrap();
        // At χ = 0°, mean(2, 4) and 1 are two equally weighted orientations.
        assert_eq!(&v[..5], &[2., 10., 2., 10., 2.]);
        assert!(v[5].is_nan());
    }
}
