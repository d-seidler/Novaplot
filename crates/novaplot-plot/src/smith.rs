//! Smith charts.
//!
//! A layer with [`crate::Coordinates::Smith`] draws the plane of the complex reflection
//! coefficient Γ inside the unit circle, with the grid of constant normalised resistance
//! (circles) and reactance (arcs). The X and Y columns of its plots are the real and imaginary
//! parts of either Γ itself or of an impedance Z, normalised by the reference impedance:
//! z = Z / Z₀ and Γ = (z − 1) / (z + 1). Line, scatter and line + symbol plots are drawn
//! (lines are straight in the Γ plane); other kinds draw nothing.
//!
//! [`crate::LayerGeometry::to_page`] of a Smith layer takes Γ (real, imaginary).

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::{Font, LineStyle};

/// What the X and Y columns of a Smith chart hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SmithData {
    /// Real and imaginary part of an impedance in ohms (normalised by the reference).
    #[default]
    Impedance,
    /// Real and imaginary part of the reflection coefficient Γ.
    Reflection,
}

choice_enum!(SmithData {
    Impedance => ("impedance", "Impedance R + jX"),
    Reflection => ("reflection", "Reflection coefficient Γ"),
});

/// The grid and data settings of a Smith chart layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmithAxes {
    /// Meaning of the X and Y columns.
    pub data: SmithData,
    /// Reference impedance Z₀ in ohms (impedance data is divided by it).
    pub reference: f64,
    /// Normalised resistances and reactances of the grid, separated by commas or spaces.
    pub values: String,
    /// Resistance circles and reactance arcs.
    pub grid: LineStyle,
    /// Outer circle (|Γ| = 1) and the real axis.
    pub frame: LineStyle,
    /// Write the grid values.
    pub labels_visible: bool,
    /// Font of the grid values.
    pub font: Font,
}

impl Default for SmithAxes {
    fn default() -> Self {
        Self {
            data: SmithData::Impedance,
            reference: 50.0,
            values: "0.2, 0.5, 1, 2, 5".into(),
            grid: LineStyle::solid(Color::rgb(0xa0, 0xa0, 0xa0), 0.5),
            frame: LineStyle::solid(Color::BLACK, 1.0),
            labels_visible: true,
            font: Font::sized(7.0),
        }
    }
}

inspectable!(SmithAxes, "Smith chart", "Grid and data of a Smith chart layer: circles of constant resistance, arcs of constant reactance, and the plots as impedances or reflection coefficients.", {
    essentials ["data", "reference", "values", "labels_visible"]
    props {
        data: "Data", "Impedance: X and Y are resistance and reactance in ohms, divided by the reference. Reflection coefficient: X and Y are the real and imaginary part of Γ.", section = Appearance;
        reference: "Reference Z₀", "Reference impedance in ohms that impedance data is normalised by (z = Z / Z₀). Use 1 for data that is already normalised.", kind = PropKind::Float { min: 1e-9, max: f64::INFINITY, step: 1.0, unit: "Ω" }, section = Appearance;
        values: "Grid values", "Normalised resistances (circles) and reactances (arcs, positive and negative) of the grid, e.g. 0.2, 0.5, 1, 2, 5.", group = "Grid", section = Appearance;
        labels_visible: "Show values", "Write the grid values along the real axis and the outer circle.", group = "Grid", section = Appearance;
    }
    children { grid => "grid", frame => "frame", font => "font" }
    lists {}
});

impl SmithAxes {
    /// The positive finite grid values, ascending.
    pub fn grid_values(&self) -> Vec<f64> {
        let mut v: Vec<f64> = self
            .values
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    }

    /// Γ of data point (`x`, `y`): the point itself for reflection data, else
    /// Γ = (z − 1) / (z + 1) with z = (x + jy) / Z₀. `None` where Γ is undefined (z = −1)
    /// or a value is missing.
    pub fn gamma(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let g = match self.data {
            SmithData::Reflection => (x, y),
            SmithData::Impedance => {
                let z0 = if self.reference.is_finite() && self.reference > 0.0 {
                    self.reference
                } else {
                    1.0
                };
                gamma_of(x / z0, y / z0)?
            }
        };
        (g.0.is_finite() && g.1.is_finite()).then_some(g)
    }
}

/// Reflection coefficient Γ = (z − 1) / (z + 1) of the normalised impedance z = r + jx;
/// `None` at z = −1.
pub fn gamma_of(r: f64, x: f64) -> Option<(f64, f64)> {
    let den = (r + 1.0).powi(2) + x * x;
    if den == 0.0 || !den.is_finite() {
        return None;
    }
    Some(((r * r + x * x - 1.0) / den, 2.0 * x / den))
}

/// Centre (on the real axis) and radius in the Γ plane of the circle of constant normalised
/// resistance `r`: centre r / (1 + r), radius 1 / (1 + r).
pub fn resistance_circle(r: f64) -> (f64, f64) {
    (r / (1.0 + r), 1.0 / (1.0 + r))
}

/// Centre (real, imaginary) and radius in the Γ plane of the circle of constant normalised
/// reactance `x`: centre (1, 1 / x), radius 1 / |x|.
pub fn reactance_circle(x: f64) -> ((f64, f64), f64) {
    ((1.0, 1.0 / x), 1.0 / x.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12
    }

    /// Exact values, worked by hand from Γ = (z − 1) / (z + 1).
    #[test]
    fn reflection_coefficients() {
        assert!(close(gamma_of(1.0, 0.0).unwrap(), (0.0, 0.0)));
        assert!(close(gamma_of(2.0, 0.0).unwrap(), (1.0 / 3.0, 0.0)));
        // z = 1 + j: Γ = j / (2 + j) = (1 + 2j) / 5.
        assert!(close(gamma_of(1.0, 1.0).unwrap(), (0.2, 0.4)));
        // Pure reactance lies on the unit circle: z = j → Γ = j.
        assert!(close(gamma_of(0.0, 1.0).unwrap(), (0.0, 1.0)));
        assert_eq!(gamma_of(-1.0, 0.0), None);
        let s = SmithAxes::default();
        assert!(close(s.gamma(50.0, 50.0).unwrap(), (0.2, 0.4)));
        let s = SmithAxes {
            data: SmithData::Reflection,
            ..s
        };
        assert_eq!(s.gamma(0.3, -0.1), Some((0.3, -0.1)));
    }

    /// Every point of constant r (or x) lies on its grid circle.
    #[test]
    fn grid_circles_hold_their_points() {
        for r in [0.2, 1.0, 5.0] {
            let (c, rad) = resistance_circle(r);
            for x in [-3.0, -0.5, 0.0, 0.7, 10.0] {
                let g = gamma_of(r, x).unwrap();
                assert!(((g.0 - c).hypot(g.1) - rad).abs() < 1e-12);
            }
        }
        for x in [-2.0, 0.5, 1.0] {
            let (c, rad) = reactance_circle(x);
            for r in [0.0, 0.3, 4.0] {
                let g = gamma_of(r, x).unwrap();
                assert!(((g.0 - c.0).hypot(g.1 - c.1) - rad).abs() < 1e-12);
            }
        }
    }
}
