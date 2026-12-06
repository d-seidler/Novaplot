//! Polar coordinate system of a layer: angle axis around the circle, radial axis outwards.
//!
//! A layer with [`Coordinates::Polar`] reads the X values of its plots as angles and the Y
//! values as radii. Line, scatter, line + symbol, area and polar map (pole figure, see
//! [`crate::pole`]) plots are drawn; other plot kinds
//! (columns, histograms, box, violin, strip, QQ, ECDF) draw nothing in a polar layer. Error
//! bars are drawn radially (Y errors) and along the arc (X errors), symbols take colour and
//! size from the modifier columns; drop lines, data labels, reference lines and colour bars
//! are not drawn.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::axis::{AxisTitle, Grid, Ticks};
use crate::style::{Dash, Font, LineStyle};

/// Coordinate system of a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Coordinates {
    /// X to the right, Y up (the usual case).
    #[default]
    Cartesian,
    /// X is an angle around the circle, Y the distance from the centre.
    Polar,
    /// X, Y and Z are the shares of three components, in a triangle (see [`crate::ternary`]).
    Ternary,
    /// Smith chart: X and Y are the real and imaginary part of an impedance or reflection
    /// coefficient (see [`crate::smith`]).
    Smith,
}

choice_enum!(Coordinates {
    Cartesian => ("cartesian", "Cartesian (X, Y)"),
    Polar => ("polar", "Polar (angle, radius)"),
    Ternary => ("ternary", "Ternary (X, Y, Z shares)"),
    Smith => ("smith", "Smith chart (impedance)"),
});

/// Unit of the angle values (the X values) of a polar layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AngleUnit {
    /// Full circle = 360.
    #[default]
    Degrees,
    /// Full circle = 2π.
    Radians,
}

choice_enum!(AngleUnit {
    Degrees => ("degrees", "Degrees"),
    Radians => ("radians", "Radians"),
});

impl AngleUnit {
    /// Degrees per unit.
    pub fn degrees(self) -> f64 {
        match self {
            AngleUnit::Degrees => 1.0,
            AngleUnit::Radians => 180.0 / std::f64::consts::PI,
        }
    }
}

/// Direction in which angles increase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AngleDirection {
    /// Counter-clockwise (mathematical convention).
    #[default]
    CounterClockwise,
    /// Clockwise (compass convention).
    Clockwise,
}

choice_enum!(AngleDirection {
    CounterClockwise => ("ccw", "Counter-clockwise"),
    Clockwise => ("cw", "Clockwise"),
});

/// Scale of the radial axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RadialScale {
    /// Radius proportional to the value.
    #[default]
    Linear,
    /// Radius proportional to log₁₀ of the value (positive values only).
    Log10,
}

choice_enum!(RadialScale {
    Linear => ("linear", "Linear"),
    Log10 => ("log10", "Log10"),
});

/// The angle axis of a polar layer: the circle, spokes and angle labels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AngleAxis {
    /// Unit of the X values.
    pub unit: AngleUnit,
    /// Direction on the page where angle 0 points, in degrees counter-clockwise from the
    /// right (0 = 3 o'clock, 90 = 12 o'clock).
    pub start: f64,
    /// Direction in which angles increase.
    pub direction: AngleDirection,
    /// First angle of the shown sector, in degrees.
    pub sector_start: f64,
    /// Last angle of the shown sector, in degrees (start + 360 = full circle).
    pub sector_end: f64,
    /// Distance between spokes in degrees (`None` = automatic).
    pub major_increment: Option<f64>,
    /// Number of minor spokes between two major spokes.
    pub minor_count: i64,
    /// Outer circle (or arc) and the edges of a sector.
    pub line: LineStyle,
    /// Spokes at the angle ticks.
    pub grid: Grid,
    /// Tick marks on the outer circle at the major spokes ("out" points away from the centre).
    pub major_ticks: Ticks,
    /// Tick marks on the outer circle at the minor spokes.
    pub minor_ticks: Ticks,
    /// Show the angle labels outside the circle.
    pub labels_visible: bool,
    /// Gap between the circle and the angle labels in points.
    pub label_offset: f64,
    /// Font of the angle labels.
    pub font: Font,
    /// Title below the polar plot (empty text: the X column's name).
    pub title: AxisTitle,
}

impl Default for AngleAxis {
    fn default() -> Self {
        Self {
            unit: AngleUnit::Degrees,
            start: 0.0,
            direction: AngleDirection::CounterClockwise,
            sector_start: 0.0,
            sector_end: 360.0,
            major_increment: None,
            minor_count: 0,
            line: LineStyle::solid(Color::BLACK, 1.0),
            grid: polar_grid(),
            major_ticks: Ticks::major(),
            minor_ticks: Ticks::minor(),
            labels_visible: true,
            label_offset: 4.0,
            font: Font::sized(9.0),
            title: hidden_title(),
        }
    }
}

const DEG_STEP: PropKind = PropKind::OptFloat {
    min: 0.0,
    max: 360.0,
    step: 5.0,
    unit: "°",
};

inspectable!(AngleAxis, "Angle axis", "The angle axis of a polar layer: the X values are angles around the circle.", {
    essentials ["unit", "start", "direction", "major_increment", "title/text" => "Title"]
    props {
        unit: "Unit", "Unit of the X values: degrees (full circle 360) or radians (full circle 2π). Labels follow the unit.", section = Appearance;
        start: "Zero direction", "Where angle 0 points, in degrees counter-clockwise from the right: 0 = right (3 o'clock), 90 = up (12 o'clock).", kind = PropKind::DEGREES, section = Appearance;
        direction: "Direction", "Counter-clockwise (mathematics) or clockwise (compass, wind roses).", section = Appearance;
        sector_start: "Sector from", "First angle shown, in degrees (also with radians). From 0 to 360 is the full circle.", kind = PropKind::Float { min: -720.0, max: 720.0, step: 15.0, unit: "°" }, group = "Sector", section = Layout;
        sector_end: "Sector to", "Last angle shown, in degrees. Less than a full turn after the start draws only a sector, e.g. 0 to 180 for a half circle.", kind = PropKind::Float { min: -720.0, max: 720.0, step: 15.0, unit: "°" }, group = "Sector", section = Layout;
        major_increment: "Major step", "Angle between labelled spokes in degrees. Auto: 30° for a full circle.", kind = DEG_STEP, group = "Ticks", section = Appearance;
        minor_count: "Minor spokes", "Number of minor spokes between two major spokes (drawn with the minor grid).", kind = PropKind::Int { min: 0, max: 20 }, group = "Ticks", section = Appearance;
        labels_visible: "Show labels", "Write the angles outside the circle.", group = "Labels", section = Appearance;
        label_offset: "Label distance", "Gap between the circle and the angle labels.", kind = PropKind::pt(0.0, 50.0), group = "Labels", section = Appearance;
    }
    children {
        line => "line",
        grid => "grid",
        major_ticks => "major_ticks",
        minor_ticks => "minor_ticks",
        font => "font",
        title => "title",
    }
    lists {}
});

/// The radial axis of a polar layer: circles and radius labels along one spoke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RadialAxis {
    /// Linear or logarithmic.
    pub scale: RadialScale,
    /// Value at the inner radius (`None` = automatic: 0, or the decade below the data on log).
    pub min: Option<f64>,
    /// Value at the outer circle (`None` = automatic, a round value above the data).
    pub max: Option<f64>,
    /// Radius of the hole in the middle, in percent of the outer radius.
    pub inner_radius: f64,
    /// Distance between circles in data units (log: decades; `None` = automatic).
    pub major_increment: Option<f64>,
    /// Number of minor circles between two major circles.
    pub minor_count: i64,
    /// Axis line along the label spoke.
    pub line: LineStyle,
    /// Circles at the radial ticks.
    pub grid: Grid,
    /// Tick marks across the label spoke at the major circles ("out" points to the labels).
    pub major_ticks: Ticks,
    /// Tick marks across the label spoke at the minor circles.
    pub minor_ticks: Ticks,
    /// Show the radius labels.
    pub labels_visible: bool,
    /// Angle of the spoke the labels sit on, in degrees (`None` = the sector start).
    pub label_angle: Option<f64>,
    /// Font of the radius labels.
    pub font: Font,
    /// Title along the label spoke, beside the radius labels (empty text: the Y column's name).
    pub title: AxisTitle,
}

impl Default for RadialAxis {
    fn default() -> Self {
        Self {
            scale: RadialScale::Linear,
            min: None,
            max: None,
            inner_radius: 0.0,
            major_increment: None,
            minor_count: 0,
            line: LineStyle::hidden(Color::BLACK, 1.0, Dash::Solid),
            grid: polar_grid(),
            // Like the axis line, hidden until switched on.
            major_ticks: Ticks {
                visible: false,
                ..Ticks::major()
            },
            minor_ticks: Ticks {
                visible: false,
                ..Ticks::minor()
            },
            labels_visible: true,
            label_angle: None,
            font: Font::sized(8.0),
            title: hidden_title(),
        }
    }
}

inspectable!(RadialAxis, "Radial axis", "The radial axis of a polar layer: the Y values are distances from the centre.", {
    essentials ["min", "max", "scale", "major_increment", "title/text" => "Title"]
    props {
        scale: "Scale", "Linear, or logarithmic for positive values spanning several decades.", section = Data;
        min: "From", "Value at the inner radius (the centre without a hole). Auto: 0 (log: the decade below the data).", section = Data;
        max: "To", "Value at the outer circle. Auto: a round value above the data.", section = Data;
        inner_radius: "Hole", "Radius of an empty hole in the middle, in percent of the outer radius. The From value lies on its edge.", kind = PropKind::percent(0.0, 90.0), section = Appearance;
        major_increment: "Major step", "Distance between labelled circles (log: in decades). Auto chooses 1, 2 or 5 × 10ⁿ.", kind = PropKind::OptFloat { min: 0.0, max: f64::INFINITY, step: 0.1, unit: "" }, group = "Ticks", section = Appearance;
        minor_count: "Minor circles", "Number of minor circles between two major circles (drawn with the minor grid).", kind = PropKind::Int { min: 0, max: 20 }, group = "Ticks", section = Appearance;
        labels_visible: "Show labels", "Write the radius values along one spoke.", group = "Labels", section = Appearance;
        label_angle: "Label spoke", "Angle in degrees of the spoke the radius labels sit on. Auto: the start of the sector.", kind = PropKind::OptFloat { min: -720.0, max: 720.0, step: 15.0, unit: "°" }, group = "Labels", section = Appearance;
    }
    children {
        line => "line",
        grid => "grid",
        major_ticks => "major_ticks",
        minor_ticks => "minor_ticks",
        font => "font",
        title => "title",
    }
    lists {}
});

/// The axes of a polar layer (used when [`crate::Layer::coordinates`] is polar).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PolarAxes {
    /// Angle axis (X values).
    pub angle: AngleAxis,
    /// Radial axis (Y values).
    pub radial: RadialAxis,
}

inspectable!(PolarAxes, "Polar axes", "Angle and radial axis of a layer in polar coordinates.", {
    essentials ["angle/unit", "angle/start", "radial/min" => "Radial minimum", "radial/max" => "Radial maximum"]
    props {}
    children { angle => "angle", radial => "radial" }
    lists {}
});

impl AngleAxis {
    /// The shown sector in degrees, start first, at most one full turn long.
    pub fn sector(&self) -> (f64, f64) {
        let (a, b) = (self.sector_start, self.sector_end);
        let (a, b) = if a.is_finite() && b.is_finite() && a != b {
            (a.min(b), a.max(b))
        } else {
            (0.0, 360.0)
        };
        (a, b.min(a + 360.0))
    }

    /// `true` if the sector is a full circle.
    pub fn full_circle(&self) -> bool {
        let (a, b) = self.sector();
        b - a >= 360.0 - 1e-9
    }
}

/// Title of a polar axis: hidden until switched on, so existing graphs keep their layout.
fn hidden_title() -> AxisTitle {
    AxisTitle {
        visible: false,
        ..AxisTitle::default()
    }
}

/// Grid of a polar axis: major lines visible, minor lines hidden.
fn polar_grid() -> Grid {
    let mut g = Grid::default();
    g.major.visible = true;
    g
}
