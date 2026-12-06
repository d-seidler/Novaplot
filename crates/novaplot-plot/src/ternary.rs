//! Ternary coordinate system of a layer: three components that add up to a whole.
//!
//! A layer with [`crate::Coordinates::Ternary`] reads the X, Y and Z columns of its plots as
//! the three components of each point. Every row is normalised to sum 1 (100 %) before it is
//! drawn, so the columns may hold any positive amounts. The triangle has X = 1 at the top
//! corner, Y = 1 at the bottom-left corner and Z = 1 at the bottom-right corner. Each axis is
//! labelled along one side, counter-clockwise: X along the left side (0 at the bottom, 1 at
//! the top), Y along the bottom side (0 at the right, 1 at the left), Z along the right side
//! (0 at the top, 1 at the bottom). Grid lines of constant X are parallel to the bottom side,
//! those of constant Y to the right side and those of constant Z to the left side.
//!
//! Line, scatter and line + symbol plots are drawn; other kinds draw nothing in a ternary
//! layer. Rows with a missing, negative or all-zero component are skipped.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::axis::Grid;
use crate::style::{Font, LineStyle};

/// How the tick labels of a ternary layer show the components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TernaryTotal {
    /// Fractions from 0 to 1.
    #[default]
    Fraction,
    /// Percentages from 0 to 100.
    Percent,
}

choice_enum!(TernaryTotal {
    Fraction => ("fraction", "Fractions (sum 1)"),
    Percent => ("percent", "Percent (sum 100)"),
});

impl TernaryTotal {
    /// The value of a whole: 1 or 100.
    pub fn whole(self) -> f64 {
        match self {
            TernaryTotal::Fraction => 1.0,
            TernaryTotal::Percent => 100.0,
        }
    }
}

/// One axis of a ternary layer: a side of the triangle with ticks, labels and grid lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TernaryAxis {
    /// Title at the corner where the component is 1. Empty = the long name of the column.
    pub title: String,
    /// Side of the triangle the axis is labelled on.
    pub line: LineStyle,
    /// Grid lines of constant value of this component.
    pub grid: Grid,
    /// Show the tick labels.
    pub labels_visible: bool,
    /// Font of the tick labels.
    pub font: Font,
    /// Font of the title.
    pub title_font: Font,
}

impl Default for TernaryAxis {
    fn default() -> Self {
        let mut grid = Grid::default();
        grid.major.visible = true;
        Self {
            title: String::new(),
            line: LineStyle::solid(Color::BLACK, 1.0),
            grid,
            labels_visible: true,
            font: Font::sized(8.0),
            title_font: Font::sized(10.0),
        }
    }
}

inspectable!(TernaryAxis, "Ternary axis", "One component of a ternary layer. A side of the triangle with ticks and labels, grid lines of constant value, and a title at the corner where the component is 100 %.", {
    essentials ["title", "labels_visible", "grid/major/visible" => "Grid"]
    props {
        title: "Title", "Text at the corner where this component is 1 (100 %). Empty: the long name of the column. Supports x^{2}, x_{i} and \\alpha.", section = Appearance;
        labels_visible: "Show labels", "Write the tick values along the side of the triangle.", group = "Labels", section = Appearance;
    }
    children { line => "line", grid => "grid", font => "font", title_font => "title_font" }
    lists {}
});

/// The axes of a ternary layer (used when [`crate::Layer::coordinates`] is ternary).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TernaryAxes {
    /// Fractions or percent in the tick labels.
    pub total: TernaryTotal,
    /// Number of intervals between the major ticks of each side.
    pub divisions: i64,
    /// Number of minor ticks between two major ticks.
    pub minor_count: i64,
    /// Length of the tick marks in points (outside the triangle).
    pub tick_length: f64,
    /// Gap between the tick marks and the labels in points.
    pub label_offset: f64,
    /// X component (top corner, labelled along the left side).
    pub x: TernaryAxis,
    /// Y component (bottom-left corner, labelled along the bottom side).
    pub y: TernaryAxis,
    /// Z component (bottom-right corner, labelled along the right side).
    pub z: TernaryAxis,
}

impl Default for TernaryAxes {
    fn default() -> Self {
        Self {
            total: TernaryTotal::Fraction,
            divisions: 5,
            minor_count: 0,
            tick_length: 4.0,
            label_offset: 2.0,
            x: TernaryAxis::default(),
            y: TernaryAxis::default(),
            z: TernaryAxis::default(),
        }
    }
}

inspectable!(TernaryAxes, "Ternary axes", "The triangle of a ternary layer: X, Y and Z are the shares of three components; each row is normalised to sum 1. X = 1 is the top corner, Y = 1 bottom left, Z = 1 bottom right.", {
    essentials ["total", "divisions", "minor_count"]
    props {
        total: "Show as", "Write the components as fractions (0 … 1) or percent (0 … 100). The data is normalised per row either way.", section = Appearance;
        divisions: "Divisions", "Number of intervals between major ticks along each side (5: every 0.2 or 20 %).", kind = PropKind::Int { min: 1, max: 20 }, group = "Ticks", section = Appearance;
        minor_count: "Minor ticks", "Number of minor ticks and grid lines between two major ticks (drawn with the minor grid).", kind = PropKind::Int { min: 0, max: 20 }, group = "Ticks", section = Appearance;
        tick_length: "Tick length", "Length of the tick marks outside the triangle.", kind = PropKind::pt(0.0, 20.0), group = "Ticks", section = Appearance;
        label_offset: "Label distance", "Gap between the tick marks and the tick labels.", kind = PropKind::pt(0.0, 50.0), group = "Ticks", section = Appearance;
    }
    children { x => "x", y => "y", z => "z" }
    lists {}
});

/// The components `(x, y, z)` normalised to sum 1, or `None` if one is missing or negative or
/// all are zero.
pub fn normalize(x: f64, y: f64, z: f64) -> Option<(f64, f64, f64)> {
    let sum = x + y + z;
    let ok = |v: f64| v.is_finite() && v >= 0.0;
    (ok(x) && ok(y) && ok(z) && sum > 0.0).then(|| (x / sum, y / sum, z / sum))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_normalised() {
        assert_eq!(normalize(2.0, 1.0, 1.0), Some((0.5, 0.25, 0.25)));
        assert_eq!(normalize(50.0, 50.0, 0.0), Some((0.5, 0.5, 0.0)));
        assert_eq!(normalize(0.0, 0.0, 0.0), None);
        assert_eq!(normalize(1.0, -0.1, 0.5), None);
        assert_eq!(normalize(1.0, f64::NAN, 0.5), None);
    }
}
