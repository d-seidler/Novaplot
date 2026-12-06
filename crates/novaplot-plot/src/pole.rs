//! Pole figures: an intensity map I(χ, φ) on a polar layer.
//!
//! A polar map plot ([`crate::PlotKind::PolarMap`]) reads the azimuth φ from the X column (in
//! the angle unit of the layer), the tilt χ in degrees from the Y column and the intensity from
//! the Z column, on a regular (χ, φ) grid. φ runs around the circle, χ outwards; the radius of
//! χ follows a [`PoleProjection`] of the sphere onto the plane:
//!
//! - linear: r = χ / χmax,
//! - stereographic (Wulff net, preserves angles): r = tan(χ/2) / tan(χmax/2),
//! - equal-area (Schmidt net, preserves areas): r = sin(χ/2) / sin(χmax/2).
//!
//! [`pole_maximum`] and [`pole_centre`] find the pole of a measured figure: the strongest grid
//! point, and the intensity-weighted mean direction on the sphere.

use novaplot_core::props::PropKind;
use novaplot_core::{choice_enum, inspectable};
use serde::{Deserialize, Serialize};

/// How the tilt χ maps to the distance from the centre of a pole figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PoleProjection {
    /// Radius proportional to χ.
    #[default]
    Linear,
    /// Stereographic projection (Wulff net): radius ∝ tan(χ/2); keeps angles.
    Stereographic,
    /// Lambert equal-area projection (Schmidt net): radius ∝ sin(χ/2); keeps areas.
    EqualArea,
}

choice_enum!(PoleProjection {
    Linear => ("linear", "Linear (χ)"),
    Stereographic => ("stereographic", "Stereographic (Wulff net)"),
    EqualArea => ("equal_area", "Equal-area (Schmidt net)"),
});

impl PoleProjection {
    /// The projected (unnormalised) distance of tilt `chi_deg` (degrees): χ for linear,
    /// tan(χ/2) for stereographic, sin(χ/2) for equal-area.
    pub fn project(self, chi_deg: f64) -> f64 {
        let half = chi_deg.to_radians() / 2.0;
        match self {
            PoleProjection::Linear => chi_deg,
            PoleProjection::Stereographic => half.tan(),
            PoleProjection::EqualArea => half.sin(),
        }
    }

    /// The tilt in degrees of projected distance `t` (inverse of [`PoleProjection::project`]).
    pub fn unproject(self, t: f64) -> f64 {
        match self {
            PoleProjection::Linear => t,
            PoleProjection::Stereographic => 2.0 * t.atan().to_degrees(),
            PoleProjection::EqualArea => 2.0 * t.clamp(-1.0, 1.0).asin().to_degrees(),
        }
    }
}

/// The radius of tilt `chi_deg` in a pole figure reaching to `chi_max_deg`, normalised so that
/// χmax lies at 1: χ/χmax (linear), tan(χ/2)/tan(χmax/2) (stereographic, Wulff) or
/// sin(χ/2)/sin(χmax/2) (equal-area, Schmidt). NaN for χmax = 0.
pub fn radius(chi_deg: f64, chi_max_deg: f64, p: PoleProjection) -> f64 {
    let max = p.project(chi_max_deg);
    if max == 0.0 {
        f64::NAN
    } else {
        p.project(chi_deg) / max
    }
}

/// Settings of polar map (pole figure) plots. The colours come from the colour map under
/// Modifiers, the contour levels and line style from the Contour settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PoleStyle {
    /// Radial projection of χ.
    pub projection: PoleProjection,
    /// Largest χ shown at the outer circle in degrees (`None` = the largest χ of the data).
    pub chi_max: Option<f64>,
    /// Draw contour lines over the colour map.
    pub contours: bool,
    /// Intensities up to this percentage of the maximum are left out of the pole centre.
    pub threshold: f64,
}

impl Default for PoleStyle {
    fn default() -> Self {
        Self {
            projection: PoleProjection::Linear,
            chi_max: None,
            contours: false,
            threshold: 0.0,
        }
    }
}

inspectable!(PoleStyle, "Pole figure", "Settings of polar map (pole figure) plots: X is the azimuth φ, Y the tilt χ in degrees, Z the intensity on a regular χ/φ grid. Colours come from the colour map under Modifiers, contour levels and lines from Contour; zero direction and sense of φ from the layer's angle axis.", {
    essentials ["projection", "chi_max", "contours", "threshold"]
    props {
        projection: "Projection", "How χ maps to the radius. Linear: r ∝ χ. Stereographic (Wulff net): r ∝ tan(χ/2), keeps angles. Equal-area (Schmidt net): r ∝ sin(χ/2), keeps areas. The radial ticks follow the projection and are labelled in χ.", section = Appearance;
        chi_max: "χ max", "Tilt at the outer circle in degrees, e.g. 5 for a partial figure or 90 for a full one. Auto: the largest χ of the data.", kind = PropKind::OptFloat { min: 0.0, max: 180.0, step: 5.0, unit: "°" }, section = Appearance;
        contours: "Contour lines", "Draw contour lines of the intensity over the colour map (levels and line style under Contour).", section = Appearance;
        threshold: "Centre threshold", "Find pole: intensities up to this percentage of the maximum are left out of the intensity-weighted centre (removes the background).", kind = PropKind::percent(0.0, 99.0), section = Appearance;
    }
    children {}
    lists {}
});

/// Intensities on a regular (φ, χ) grid, angles in degrees.
#[derive(Debug, Clone, PartialEq)]
pub struct PoleGrid {
    /// Azimuths φ in degrees, ascending.
    pub phi: Vec<f64>,
    /// Tilts χ in degrees, ascending.
    pub chi: Vec<f64>,
    /// Intensity at `(phi[i], chi[j])` at index `j * phi.len() + i`; NaN = missing.
    pub intensity: Vec<f64>,
}

impl PoleGrid {
    /// Intensity at (`phi[i]`, `chi[j]`).
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.intensity
            .get(j * self.phi.len() + i)
            .copied()
            .unwrap_or(f64::NAN)
    }

    /// Number of φ columns to use: the last is left out when it repeats the first one turn
    /// later (0° and 360°).
    fn phi_count(&self) -> usize {
        let n = self.phi.len();
        if n >= 2 && (self.phi[n - 1] - self.phi[0] - 360.0).abs() < 1e-6 {
            n - 1
        } else {
            n
        }
    }
}

/// The strongest grid point of a pole figure as (χ, φ, intensity), angles in degrees; `None`
/// without a finite intensity.
pub fn pole_maximum(grid: &PoleGrid) -> Option<(f64, f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    for j in 0..grid.chi.len() {
        for i in 0..grid.phi_count() {
            let v = grid.at(i, j);
            if v.is_finite() && best.is_none_or(|b| v > b.2) {
                best = Some((grid.chi[j], grid.phi[i], v));
            }
        }
    }
    best
}

/// Cell edges around ascending grid values: midpoints, half a spacing beyond the ends.
fn edges(v: &[f64]) -> Vec<f64> {
    let n = v.len();
    if n < 2 {
        return v.iter().flat_map(|x| [*x - 0.5, *x + 0.5]).collect();
    }
    let mut e = Vec::with_capacity(n + 1);
    e.push(v[0] - (v[1] - v[0]) / 2.0);
    e.extend(v.windows(2).map(|w| (w[0] + w[1]) / 2.0));
    e.push(v[n - 1] + (v[n - 1] - v[n - 2]) / 2.0);
    e
}

/// The intensity-weighted mean direction of a pole figure as (χ, φ) in degrees: every grid
/// point is a unit vector (sin χ cos φ, sin χ sin φ, cos χ) weighted by its intensity above
/// `threshold` (I − threshold, nothing below) and the solid angle of its grid cell; the sum is
/// normalised and turned back into angles. `None` if no intensity exceeds the threshold.
pub fn pole_centre(grid: &PoleGrid, threshold: f64) -> Option<(f64, f64)> {
    let np = grid.phi_count();
    let pe = edges(&grid.phi[..np]);
    let ce: Vec<f64> = edges(&grid.chi)
        .into_iter()
        .map(|c| c.clamp(0.0, 180.0))
        .collect();
    let mut sum = [0.0f64; 3];
    for j in 0..grid.chi.len() {
        let band = ce[j].to_radians().cos() - ce[j + 1].to_radians().cos();
        let (s, c) = grid.chi[j].to_radians().sin_cos();
        for i in 0..np {
            let w = (grid.at(i, j) - threshold).max(0.0);
            if !w.is_finite() || w == 0.0 {
                continue;
            }
            let w = w * band * (pe[i + 1] - pe[i]).abs().to_radians();
            let (sp, cp) = grid.phi[i].to_radians().sin_cos();
            sum[0] += w * s * cp;
            sum[1] += w * s * sp;
            sum[2] += w * c;
        }
    }
    let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
    if !len.is_finite() || len <= 0.0 {
        return None;
    }
    let chi = (sum[2] / len).clamp(-1.0, 1.0).acos().to_degrees();
    let phi = if sum[0].hypot(sum[1]) < len * 1e-12 {
        0.0
    } else {
        sum[1].atan2(sum[0]).to_degrees().rem_euclid(360.0)
    };
    Some((chi, phi))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn projection_reference_values() {
        use PoleProjection::*;
        assert!(close(radius(90.0, 90.0, Stereographic), 1.0, 1e-12));
        // tan(22.5°) = √2 − 1.
        assert!(close(radius(45.0, 90.0, Stereographic), 0.41421, 1e-5));
        // sin(22.5°) / sin(45°).
        assert!(close(radius(45.0, 90.0, EqualArea), 0.54120, 1e-5));
        assert!(close(radius(90.0, 90.0, EqualArea), 1.0, 1e-12));
        assert!(close(radius(2.5, 5.0, Linear), 0.5, 1e-12));
        assert!(radius(1.0, 0.0, Linear).is_nan());
        for p in [Linear, Stereographic, EqualArea] {
            assert_eq!(radius(0.0, 30.0, p), 0.0);
            assert!(close(p.unproject(p.project(37.0)), 37.0, 1e-9), "{p:?}");
        }
    }

    /// 11 φ scans (0–355°, 5° steps) at χ = 0, 0.5, …, 5° with a Gaussian pole (σ = 0.5°) at
    /// χ = 1.5°, φ = 120° on a background of `background`.
    fn synthetic(background: f64) -> PoleGrid {
        let phi: Vec<f64> = (0..72).map(|i| i as f64 * 5.0).collect();
        let chi: Vec<f64> = (0..11).map(|j| j as f64 * 0.5).collect();
        let unit = |c: f64, p: f64| {
            let (c, p) = (c.to_radians(), p.to_radians());
            [c.sin() * p.cos(), c.sin() * p.sin(), c.cos()]
        };
        let pole = unit(1.5, 120.0);
        let mut intensity = Vec::new();
        for &c in &chi {
            for &p in &phi {
                let v = unit(c, p);
                let dot = (v[0] * pole[0] + v[1] * pole[1] + v[2] * pole[2]).clamp(-1.0, 1.0);
                let d = dot.acos().to_degrees();
                intensity.push(background + 1000.0 * (-d * d / (2.0 * 0.25)).exp());
            }
        }
        PoleGrid {
            phi,
            chi,
            intensity,
        }
    }

    #[test]
    fn maximum_of_synthetic_pole() {
        let (chi, phi, i) = pole_maximum(&synthetic(0.0)).unwrap();
        assert!(
            close(chi, 1.5, 1e-12) && close(phi, 120.0, 1e-12),
            "{chi} {phi}"
        );
        assert!(close(i, 1000.0, 1e-6));
        assert!(
            pole_maximum(&PoleGrid {
                phi: vec![0.0],
                chi: vec![0.0],
                intensity: vec![f64::NAN]
            })
            .is_none()
        );
    }

    #[test]
    fn centre_of_synthetic_pole() {
        let (chi, phi) = pole_centre(&synthetic(0.0), 0.0).unwrap();
        // Within 0.1° on the sphere: χ directly, φ as an arc at χ.
        assert!(close(chi, 1.5, 0.1), "χ = {chi}");
        assert!((phi - 120.0).abs() * 1.5f64.to_radians() < 0.1, "φ = {phi}");
        // A flat background pulls the mean towards the middle; the threshold removes it.
        let bg = synthetic(5.0);
        let (pulled, _) = pole_centre(&bg, 0.0).unwrap();
        assert!(pulled < 1.4, "{pulled}");
        let (chi, phi) = pole_centre(&bg, 5.0).unwrap();
        assert!(close(chi, 1.5, 0.1), "{chi}");
        assert!((phi - 120.0).abs() * 1.5f64.to_radians() < 0.1, "{phi}");
        assert!(pole_centre(&bg, 2000.0).is_none());
    }

    #[test]
    fn repeated_last_azimuth_counts_once() {
        let mut g = synthetic(0.0);
        let n = g.phi.len();
        // Add φ = 360° as a copy of φ = 0°.
        g.phi.push(360.0);
        let mut z = Vec::new();
        for j in 0..g.chi.len() {
            z.extend_from_slice(&g.intensity[j * n..(j + 1) * n]);
            z.push(g.intensity[j * n]);
        }
        g.intensity = z;
        let (chi, phi) = pole_centre(&g, 0.0).unwrap();
        let (c0, p0) = pole_centre(&synthetic(0.0), 0.0).unwrap();
        assert!(close(chi, c0, 1e-9) && close(phi, p0, 1e-9));
    }
}
