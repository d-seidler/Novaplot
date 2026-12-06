//! Radar (spider) charts.
//!
//! Each radar plot (one Y column) is one closed polygon, and each row is one
//! spoke: row i lies on spoke i at the distance of its Y value from the centre. All radar
//! plots of a layer share the spokes and the radial scale. The spokes are labelled with the
//! X column of the first radar plot (texts or numbers; without an X column 1, 2, …).
//!
//! A Cartesian layer with at least one visible radar plot is drawn as a radar chart: the
//! settings in [`RadarAxes`] replace the X and Y axes, and other plot kinds draw nothing.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, inspectable};
use serde::{Deserialize, Serialize};

use crate::axis::Grid;
use crate::polar::AngleDirection;
use crate::style::{Font, LineStyle};

/// The spokes and radial scale of a radar chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RadarAxes {
    /// Page direction of the first spoke, in degrees counter-clockwise from the right.
    pub start: f64,
    /// Direction in which the rows follow each other.
    pub direction: AngleDirection,
    /// Value at the centre (`None` = 0, or a round value below negative data).
    pub min: Option<f64>,
    /// Value at the end of the spokes (`None` = a round value above the data).
    pub max: Option<f64>,
    /// Distance between grid rings in data units (`None` = automatic).
    pub major_increment: Option<f64>,
    /// Grid rings are polygons through the spokes; otherwise circles.
    pub polygon_grid: bool,
    /// The spokes from the centre outwards.
    pub spokes: LineStyle,
    /// Rings at the radial ticks.
    pub grid: Grid,
    /// Write the row labels at the ends of the spokes.
    pub labels_visible: bool,
    /// Gap between the end of a spoke and its label in points.
    pub label_offset: f64,
    /// Font of the spoke labels.
    pub font: Font,
    /// Write the values of the rings along the first spoke.
    pub values_visible: bool,
    /// Font of the ring values.
    pub value_font: Font,
}

impl Default for RadarAxes {
    fn default() -> Self {
        let mut grid = Grid::default();
        grid.major.visible = true;
        Self {
            start: 90.0,
            direction: AngleDirection::Clockwise,
            min: None,
            max: None,
            major_increment: None,
            polygon_grid: true,
            spokes: LineStyle::solid(Color::rgb(0x80, 0x80, 0x80), 0.75),
            grid,
            labels_visible: true,
            label_offset: 4.0,
            font: Font::sized(9.0),
            values_visible: true,
            value_font: Font::sized(7.0),
        }
    }
}

inspectable!(RadarAxes, "Radar axes", "Spokes and rings of a radar (spider) chart. Each radar plot (Y column) is one polygon; each row is one spoke, labelled with the X column of the first radar plot.", {
    essentials ["min", "max", "major_increment", "start", "direction", "labels_visible"]
    props {
        start: "First spoke", "Direction of the first row's spoke, in degrees counter-clockwise from the right: 90 = up.", kind = PropKind::DEGREES, section = Appearance;
        direction: "Direction", "Order of the spokes: clockwise (usual for radar charts) or counter-clockwise.", section = Appearance;
        min: "From", "Value at the centre. Auto: 0 (or a round value below negative data).", group = "Scale", section = Data;
        max: "To", "Value at the ends of the spokes. Auto: a round value above the data.", group = "Scale", section = Data;
        major_increment: "Ring step", "Distance between grid rings in data units. Auto chooses 1, 2 or 5 × 10ⁿ.", kind = PropKind::OptFloat { min: 0.0, max: f64::INFINITY, step: 0.1, unit: "" }, group = "Scale", section = Data;
        polygon_grid: "Polygon rings", "Draw the grid rings as polygons through the spokes (spider web); off: circles.", group = "Scale", section = Data;
        labels_visible: "Show labels", "Write the row labels (X column) at the ends of the spokes.", group = "Labels", section = Appearance;
        label_offset: "Label distance", "Gap between the end of a spoke and its label.", kind = PropKind::pt(0.0, 50.0), group = "Labels", section = Appearance;
        values_visible: "Show values", "Write the values of the grid rings along the first spoke.", group = "Labels", section = Appearance;
    }
    children { spokes => "spokes", grid => "grid", font => "font", value_font => "value_font" }
    lists {}
});
