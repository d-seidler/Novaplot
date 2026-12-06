//! Peak integration (PK-03): area, centroid, FWHM and area fraction of found peaks.

use super::{Peak, PeakError, ascending, check_lengths, require};

/// Where the integration of each peak starts and ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum IntegrationLimits {
    /// From the left to the right base of the peak ([`Peak::left_base`], [`Peak::right_base`]),
    /// but not beyond the lowest point (highest for a dip) between the peak and its
    /// neighbouring peaks: the bases of a high peak can lie beyond lower neighbours, which
    /// would otherwise be counted twice.
    #[default]
    Bases,
    /// Between the two ends of the measured width ([`Peak::left_x`], [`Peak::right_x`]);
    /// with `rel_height = 0.5` the half-height positions.
    Width,
    /// Given x limits `(from, to)`, one pair per peak (in any order).
    Given(Vec<(f64, f64)>),
}

/// Measurements of one integrated peak ([`integrate_peaks`], [`integrate_range`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeakIntegral {
    /// Lower x limit of the integration.
    pub from: f64,
    /// Upper x limit of the integration.
    pub to: f64,
    /// Signed area `∫ y dx` from `from` to `to` (negative for a dip below zero).
    pub area: f64,
    /// Centroid (first moment) `∫ x y dx / ∫ y dx`.
    pub centroid: f64,
    /// x of the data point with the largest `|y|` within the limits.
    pub x_max: f64,
    /// y at `x_max` (signed).
    pub height: f64,
    /// Full width at half `height`: the distance between the points left and right of
    /// `x_max` where `|y|` first falls to `|height| / 2` (linear interpolation). NaN if `|y|`
    /// does not fall that far within the limits.
    pub fwhm: f64,
    /// `|area|` divided by the sum of `|area|` over all integrated peaks (1 for
    /// [`integrate_range`]).
    pub area_fraction: f64,
}

/// Integrates `y` (usually baseline-subtracted) over `[from, to]` by the trapezoid rule.
///
/// x must be monotonic (ascending or descending) and may be unevenly spaced; the limits may
/// be given in any order and need not be data points: the data is interpolated linearly at
/// the limits, and the integral is the exact integral of that piecewise linear curve
/// (areas count positive for positive y, whatever the direction of x). Segments touching a
/// non-finite x or y are skipped.
pub fn integrate_range(
    x: &[f64],
    y: &[f64],
    from: f64,
    to: f64,
) -> Result<PeakIntegral, PeakError> {
    check_lengths(x, y)?;
    ascending(x)?;
    require(from.is_finite() && to.is_finite(), || {
        "integration limits must be finite".into()
    })?;
    let (a, b) = if from <= to { (from, to) } else { (to, from) };
    let (mut area, mut moment) = (0.0, 0.0);
    for i in 0..x.len().saturating_sub(1) {
        let (mut x0, mut y0, mut x1, mut y1) = (x[i], y[i], x[i + 1], y[i + 1]);
        if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
            continue;
        }
        if x0 > x1 {
            (x0, y0, x1, y1) = (x1, y1, x0, y0);
        }
        let (u, v) = (x0.max(a), x1.min(b));
        if v <= u {
            continue;
        }
        let at = |t: f64| y0 + (y1 - y0) * (t - x0) / (x1 - x0);
        let (yu, yv) = (at(u), at(v));
        area += 0.5 * (v - u) * (yu + yv);
        // Exact ∫ x·y dx for y linear between (u, yu) and (v, yv).
        moment += (v - u) / 6.0 * (u * (2.0 * yu + yv) + v * (yu + 2.0 * yv));
    }

    // The extreme point within the limits and the half-height crossings around it.
    let inside: Vec<usize> = (0..x.len())
        .filter(|&i| x[i] >= a && x[i] <= b && y[i].is_finite())
        .collect();
    let (x_max, height, fwhm) = match inside
        .iter()
        .max_by(|&&i, &&j| y[i].abs().total_cmp(&y[j].abs()))
    {
        Some(&k) => (x[k], y[k], half_width(x, y, &inside, k)),
        None => (f64::NAN, f64::NAN, f64::NAN),
    };
    Ok(PeakIntegral {
        from: a,
        to: b,
        area,
        centroid: moment / area,
        x_max,
        height,
        fwhm,
        area_fraction: 1.0,
    })
}

/// Full width at half of `|y[k]|`, searching only the points in `inside` (consecutive
/// indices with finite y).
fn half_width(x: &[f64], y: &[f64], inside: &[usize], k: usize) -> f64 {
    let half = 0.5 * y[k].abs();
    let pos = inside.iter().position(|&i| i == k).unwrap_or(0);
    let crossing = |step: &mut dyn Iterator<Item = (usize, usize)>| -> Option<f64> {
        for (i, j) in step {
            // i is the point nearer the maximum, j the next one outward.
            if j.abs_diff(i) != 1 {
                return None;
            }
            let (ai, aj) = (y[i].abs(), y[j].abs());
            if aj <= half {
                let t = (ai - half) / (ai - aj);
                return Some(x[i] + t * (x[j] - x[i]));
            }
        }
        None
    };
    let left = crossing(&mut inside[..=pos].windows(2).rev().map(|w| (w[1], w[0])));
    let right = crossing(&mut inside[pos..].windows(2).map(|w| (w[0], w[1])));
    match (left, right) {
        (Some(l), Some(r)) => (r - l).abs(),
        _ => f64::NAN,
    }
}

/// Integrates every peak of `peaks` (found in the same `x`, `y`) between the given limits
/// and fills in [`PeakIntegral::area_fraction`]. See [`integrate_range`].
///
/// Pass baseline-subtracted data ([`subtract`](super::subtract)); for dips found with
/// `negative` the areas come out negative.
pub fn integrate_peaks(
    x: &[f64],
    y: &[f64],
    peaks: &[Peak],
    limits: &IntegrationLimits,
) -> Result<Vec<PeakIntegral>, PeakError> {
    check_lengths(x, y)?;
    if let IntegrationLimits::Given(l) = limits
        && l.len() != peaks.len()
    {
        return Err(PeakError::LengthMismatch {
            x: peaks.len(),
            y: l.len(),
        });
    }
    let n = x.len();
    require(
        peaks.iter().all(|p| {
            p.index < n && p.left_base <= p.index && p.index <= p.right_base && p.right_base < n
        }),
        || "peak indices are outside the data".into(),
    )?;
    // Neighbouring peak indices, for clipping the bases.
    let mut order: Vec<usize> = peaks.iter().map(|p| p.index).collect();
    order.sort_unstable();
    let valley = |p: &Peak, a: usize, b: usize| -> usize {
        // A dip lies below its bases, a peak above them; the sign of the height does not
        // tell (dips on positive ground, peaks on a negative offset).
        let dip = y[p.index] < y[p.left_base].max(y[p.right_base]);
        let s = if dip { -1.0 } else { 1.0 };
        (a..=b)
            .filter(|&i| y[i].is_finite())
            .min_by(|&i, &j| (s * y[i]).total_cmp(&(s * y[j])))
            .unwrap_or(p.index)
    };
    let clipped_bases = |p: &Peak| -> (f64, f64) {
        let pos = order.partition_point(|&i| i < p.index);
        let left = match pos.checked_sub(1).map(|q| order[q]) {
            Some(prev) => p.left_base.max(valley(p, prev, p.index)),
            None => p.left_base,
        };
        let right = match order[pos..].iter().find(|&&i| i > p.index) {
            Some(&next) => p.right_base.min(valley(p, p.index, next)),
            None => p.right_base,
        };
        (x[left], x[right])
    };
    let mut out = peaks
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let (from, to) = match limits {
                IntegrationLimits::Bases => clipped_bases(p),
                IntegrationLimits::Width => (p.left_x, p.right_x),
                IntegrationLimits::Given(l) => l[k],
            };
            integrate_range(x, y, from, to)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let total: f64 = out.iter().map(|p| p.area.abs()).sum();
    for p in &mut out {
        p.area_fraction = p.area.abs() / total;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::peaks::testdata::{PEAKS, grid, peaks};
    use crate::peaks::{FindPeaksOptions, find_peaks};

    const FWHM_PER_SIGMA: f64 = 2.354_820_045_030_949_4;

    #[test]
    fn gaussian_area_centroid_and_fwhm() {
        // a = 3, μ = 2, σ = 0.5 on a fine grid over ±10σ: area a·σ·√(2π).
        let x: Vec<f64> = (0..=4000).map(|i| -3.0 + 0.0025 * f64::from(i)).collect();
        let y: Vec<f64> = x
            .iter()
            .map(|&x| 3.0 * (-0.5 * ((x - 2.0) / 0.5f64).powi(2)).exp())
            .collect();
        let r = integrate_range(&x, &y, -3.0, 7.0).unwrap();
        let exact = 3.0 * 0.5 * (2.0 * PI).sqrt();
        assert!((r.area - exact).abs() < 1e-9 * exact, "{}", r.area);
        assert!((r.centroid - 2.0).abs() < 1e-9);
        assert_eq!(r.x_max, 2.0);
        assert_eq!(r.height, 3.0);
        assert!((r.fwhm - 0.5 * FWHM_PER_SIGMA).abs() < 1e-5, "{}", r.fwhm);
        assert_eq!(r.area_fraction, 1.0);
    }

    #[test]
    fn partial_segments_descending_x_and_negative_peaks() {
        // y = x on [0, 4]: ∫₀.₅^2.5 x dx = 3; centroid = (∫x² dx)/3 = (2.5³ − 0.5³)/9.
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y = [0.0, 1.0, 2.0, 3.0, 4.0];
        let r = integrate_range(&x, &y, 2.5, 0.5).unwrap();
        assert!((r.area - 3.0).abs() < 1e-14);
        assert!((r.centroid - (2.5f64.powi(3) - 0.125) / 9.0).abs() < 1e-14);
        assert_eq!((r.from, r.to), (0.5, 2.5));
        // Descending x gives the same area; a negated signal gives the negated area.
        let xr: Vec<f64> = x.iter().rev().copied().collect();
        let yr: Vec<f64> = y.iter().rev().map(|v| -v).collect();
        let r2 = integrate_range(&xr, &yr, 0.5, 2.5).unwrap();
        assert!((r2.area + 3.0).abs() < 1e-14);
        assert!((r2.centroid - r.centroid).abs() < 1e-14);
        assert_eq!(r2.height, -2.0);
        // Errors.
        assert!(integrate_range(&x, &y[..3], 0.0, 1.0).is_err());
        assert!(integrate_range(&x, &y, f64::NAN, 1.0).is_err());
        assert!(integrate_range(&[0.0, 2.0, 1.0], &[0.0; 3], 0.0, 1.0).is_err());
    }

    #[test]
    fn bases_of_dips_on_positive_ground_and_peaks_below_zero() {
        // Dips found with `negative` have a positive height here; they were clipped at their
        // own minimum (x 0…2 instead of 0…4). Likewise peaks on a negative offset.
        let x: Vec<f64> = (0..9).map(f64::from).collect();
        let y = [1.0, 0.9, 0.5, 0.9, 1.0, 0.9, 0.6, 0.9, 1.0];
        let opts = FindPeaksOptions {
            negative: true,
            ..FindPeaksOptions::default()
        };
        let dips = find_peaks(&x, &y, &opts).unwrap();
        assert_eq!(dips.len(), 2);
        let r = integrate_peaks(&x, &y, &dips, &IntegrationLimits::Bases).unwrap();
        assert_eq!((r[0].from, r[0].to), (0.0, 4.0));
        assert_eq!((r[1].from, r[1].to), (4.0, 8.0));
        let y: Vec<f64> = [-10.0, -9.0, -5.0, -9.0, -10.0, -9.0, -6.0, -9.0, -10.0].to_vec();
        let found = find_peaks(&x, &y, &FindPeaksOptions::default()).unwrap();
        let r = integrate_peaks(&x, &y, &found, &IntegrationLimits::Bases).unwrap();
        assert_eq!((r[0].from, r[0].to), (0.0, 4.0));
        // Trapezoid over (0,−10) (1,−9) (2,−5) (3,−9) (4,−10): −9.5 − 7 − 7 − 9.5 = −33.
        assert!((r[0].area + 33.0).abs() < 1e-12, "{}", r[0].area);
    }

    #[test]
    fn integrates_found_peaks() {
        let x = grid();
        let y: Vec<f64> = x.iter().map(|&x| peaks(x)).collect();
        let found = find_peaks(&x, &y, &FindPeaksOptions::default()).unwrap();
        assert_eq!(found.len(), 4);
        let r = integrate_peaks(&x, &y, &found, &IntegrationLimits::Bases).unwrap();
        let exact: Vec<f64> = PEAKS
            .iter()
            .map(|&(a, _, s)| a * s * (2.0 * PI).sqrt())
            .collect();
        let total: f64 = exact.iter().sum();
        for ((r, &(a, mu, s)), e) in r.iter().zip(&PEAKS).zip(&exact) {
            // Bases lie between the peaks: the overlap of the tails costs < 0.1 %.
            assert!((r.area - e).abs() < 1e-3 * e, "{} vs {e}", r.area);
            assert!((r.centroid - mu).abs() < 0.05, "{} vs {mu}", r.centroid);
            assert_eq!(r.x_max, mu);
            assert!((r.height - a).abs() < 1e-6);
            assert!((r.fwhm - s * FWHM_PER_SIGMA).abs() < 1e-2 * s);
            assert!((r.area_fraction - e / total).abs() < 1e-3);
        }
        let sum: f64 = r.iter().map(|p| p.area_fraction).sum();
        assert!((sum - 1.0).abs() < 1e-12);

        // Half-height limits: 76.1 % of a Gaussian's area lies within ±FWHM/2.
        let w = integrate_peaks(&x, &y, &found, &IntegrationLimits::Width).unwrap();
        for (w, e) in w.iter().zip(&exact) {
            assert!((w.area / e - 0.760_968_6).abs() < 2e-3, "{}", w.area / e);
        }

        // Given limits: one pair per peak.
        let given = IntegrationLimits::Given(vec![(150.0, 250.0); 4]);
        let g = integrate_peaks(&x, &y, &found, &given).unwrap();
        assert!(
            g.iter()
                .all(|p| p.area == g[0].area && (p.area_fraction - 0.25).abs() < 1e-12)
        );
        let short = IntegrationLimits::Given(vec![(0.0, 1.0)]);
        assert!(matches!(
            integrate_peaks(&x, &y, &found, &short),
            Err(PeakError::LengthMismatch { .. })
        ));
    }

    #[test]
    fn fwhm_is_nan_when_the_peak_is_cut() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y = [0.0, 1.0, 2.0, 1.9];
        let r = integrate_range(&x, &y, 0.0, 3.0).unwrap();
        assert!(r.fwhm.is_nan());
        assert_eq!(r.x_max, 2.0);
    }
}
