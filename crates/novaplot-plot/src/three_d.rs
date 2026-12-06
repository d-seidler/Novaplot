//! 3D layers: a box with X, Y and Z axes seen by a camera, and the 3D plot kinds.
//!
//! A layer with a 3D plot ([`crate::PlotKind::is_3d`]: surface, wireframe, 3D scatter or 3D
//! bars) becomes a 3D layer, like a radar or pie plot turns its layer into that chart. Its box,
//! axes and camera are set in [`ThreeDAxes`] (`layer.three_d`) instead of [`crate::Layer::axes`].
//! Surfaces, wireframes and bars read X, Y and the Z column on a regular grid (every X with
//! every Y, like heatmaps); 3D scatter plots read X, Y and Z per row. Other plot kinds draw
//! nothing in a 3D layer.
//!
//! The scene is projected onto the page and depth-sorted (painter's algorithm), so it is an
//! ordinary 2-D drawing that every export format shows unchanged.
//!
//! # Camera
//!
//! The data range of each axis is mapped onto the box: X onto −1 … 1, Y onto
//! −[`ThreeDAxes::depth_ratio`] … +, Z onto −[`ThreeDAxes::height_ratio`] … +. The camera
//! looks at the centre of the box. With azimuth φ and elevation θ a box point (x, y, z) has
//! the view coordinates
//!
//! ```text
//! h     =  x·cos φ + y·sin φ                      (right on the page)
//! d     = −x·sin φ + y·cos φ                      (horizontal depth, away from the viewer)
//! v     =  z·cos θ + d·sin θ                      (up on the page)
//! depth =  d·cos θ − z·sin θ                      (away from the viewer)
//! ```
//!
//! so azimuth 0 and elevation 0 look along +Y with X to the right and Z up, and positive
//! elevations look down onto the box. With perspective on, `h` and `v` are scaled by
//! `D / (D + depth)` with the camera distance `D` = [`ThreeDAxes::distance`] (in box half-widths).

use novaplot_core::props::PropKind;
use novaplot_core::{Color, inspectable};
use serde::{Deserialize, Serialize};

use crate::axis::Grid;
use crate::style::{FillStyle, Font, LineStyle};

/// Degrees of rotation per point of mouse drag used by [`ThreeDAxes::rotate_by`].
pub const DRAG_DEGREES_PER_PT: f64 = 0.5;

/// One axis of a 3D layer: range, line with ticks and labels, grid lines on the back walls,
/// and title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreeDAxis {
    /// Title next to the axis. Empty = the long name (or short name) of the column.
    pub title: String,
    /// Start of the range; `None` = automatic (from the data, rounded to ticks).
    pub min: Option<f64>,
    /// End of the range; `None` = automatic.
    pub max: Option<f64>,
    /// Approximate number of major tick intervals.
    pub ticks: i64,
    /// The axis line along an edge of the box, with its tick marks.
    pub line: LineStyle,
    /// Grid lines at the major and minor ticks on the back walls of the box.
    pub grid: Grid,
    /// Number of minor ticks between two major ticks.
    pub minor_count: i64,
    /// Show the tick labels.
    pub labels_visible: bool,
    /// Font of the tick labels.
    pub font: Font,
    /// Font of the title.
    pub title_font: Font,
}

impl Default for ThreeDAxis {
    fn default() -> Self {
        let mut grid = Grid::default();
        grid.major.visible = true;
        Self {
            title: String::new(),
            min: None,
            max: None,
            ticks: 5,
            line: LineStyle::solid(Color::BLACK, 0.75),
            grid,
            minor_count: 0,
            labels_visible: true,
            font: Font::sized(8.0),
            title_font: Font::sized(10.0),
        }
    }
}

inspectable!(ThreeDAxis, "3D axis", "One axis of a 3D layer: its range, the axis line with ticks and labels along an edge of the box, grid lines on the back walls, and the title.", {
    essentials ["min", "max", "title", "ticks", "labels_visible"]
    props {
        title: "Title", "Text next to the axis. Empty: the long name of the column. Supports x^{2}, x_{i} and \\alpha.", section = Appearance;
        min: "From", "Start of the axis range. Auto: from the data, rounded to a tick.", group = "Scale", section = Data;
        max: "To", "End of the axis range. Auto: from the data, rounded to a tick.", group = "Scale", section = Data;
        ticks: "Tick count", "Approximate number of intervals between major ticks.", kind = PropKind::Int { min: 1, max: 20 }, group = "Ticks", section = Appearance;
        minor_count: "Minor ticks", "Number of minor grid lines between two major ticks.", kind = PropKind::Int { min: 0, max: 20 }, group = "Ticks", section = Appearance;
        labels_visible: "Show labels", "Write the tick values next to the axis.", group = "Labels", section = Appearance;
    }
    children { line => "line", grid => "grid", font => "font", title_font => "title_font" }
    lists {}
});

/// The box, axes and camera of a 3D layer (a layer with a 3D plot; see [`crate::three_d`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThreeDAxes {
    /// Rotation of the box about the vertical (Z) axis in degrees; 0 looks along +Y.
    pub azimuth: f64,
    /// Height of the camera above the floor plane in degrees: 0 looks horizontally, 90 from
    /// straight above, negative values from below.
    pub elevation: f64,
    /// Perspective projection (nearer parts larger); off = parallel projection.
    pub perspective: bool,
    /// Distance of the camera from the centre of the box in box half-widths (perspective only).
    pub distance: f64,
    /// Magnification of the box in percent (100 = the projected box fills the layer).
    pub zoom: f64,
    /// Depth (Y) of the box relative to its width (X).
    pub depth_ratio: f64,
    /// Height (Z) of the box relative to its width (X).
    pub height_ratio: f64,
    /// Fill of the three back walls (floor and two side walls).
    pub walls: FillStyle,
    /// Edges of the back walls.
    pub frame: LineStyle,
    /// Also draw the front edges of the box (over the data).
    pub front_edges: bool,
    /// Length of the tick marks in points (outside the box).
    pub tick_length: f64,
    /// Gap between the tick marks and the labels in points.
    pub label_offset: f64,
    /// X axis (along the floor).
    pub x: ThreeDAxis,
    /// Y axis (along the floor).
    pub y: ThreeDAxis,
    /// Z axis (vertical).
    pub z: ThreeDAxis,
}

impl Default for ThreeDAxes {
    fn default() -> Self {
        Self {
            azimuth: 35.0,
            elevation: 25.0,
            perspective: false,
            distance: 5.0,
            zoom: 100.0,
            depth_ratio: 1.0,
            height_ratio: 0.75,
            walls: FillStyle::solid(Color::rgb(0xf4, 0xf4, 0xf4)),
            frame: LineStyle::solid(Color::rgb(0x80, 0x80, 0x80), 0.5),
            front_edges: false,
            tick_length: 4.0,
            label_offset: 2.0,
            x: ThreeDAxis::default(),
            y: ThreeDAxis::default(),
            z: ThreeDAxis::default(),
        }
    }
}

inspectable!(ThreeDAxes, "3D axes", "The box and camera of a 3D layer. A 3D layer is one with a surface, wireframe, 3D scatter or 3D bar plot. Settings: viewing angles, perspective, zoom, the proportions of the box, its back walls and the X, Y and Z axes.", {
    essentials ["azimuth", "elevation", "zoom", "perspective"]
    props {
        azimuth: "Azimuth", "Rotation of the box about its vertical axis. 0°: looking along the Y axis, X to the right.", kind = PropKind::DEGREES, group = "Camera", section = Layout;
        elevation: "Elevation", "Height of the viewpoint: 0° looks horizontally, 90° from straight above, negative values from below.", kind = PropKind::Float { min: -90.0, max: 90.0, step: 1.0, unit: "°" }, group = "Camera", section = Layout;
        perspective: "Perspective", "Draw nearer parts larger (central projection). Off: parallel projection, equal lengths stay equal.", group = "Camera", section = Layout;
        distance: "Camera distance", "Distance of the camera from the centre of the box, in half box widths (perspective only). Smaller values exaggerate the perspective.", kind = PropKind::Float { min: 1.5, max: 100.0, step: 0.5, unit: "" }, group = "Camera", section = Advanced;
        zoom: "Zoom", "Size of the box: at 100 % the box (seen from the current angles) fills the layer.", kind = PropKind::percent(10.0, 400.0), group = "Camera", section = Layout;
        depth_ratio: "Depth", "Depth (Y) of the box relative to its width (X).", kind = PropKind::Float { min: 0.1, max: 10.0, step: 0.05, unit: "" }, group = "Box", section = Layout;
        height_ratio: "Height", "Height (Z) of the box relative to its width (X).", kind = PropKind::Float { min: 0.1, max: 10.0, step: 0.05, unit: "" }, group = "Box", section = Layout;
        front_edges: "Front edges", "Also draw the edges of the box in front of the data.", group = "Box", section = Advanced;
        tick_length: "Tick length", "Length of the tick marks outside the box.", kind = PropKind::pt(0.0, 20.0), group = "Ticks", section = Appearance;
        label_offset: "Label distance", "Gap between the tick marks and the tick labels.", kind = PropKind::pt(0.0, 50.0), group = "Ticks", section = Appearance;
    }
    children { walls => "walls", frame => "frame", x => "x", y => "y", z => "z" }
    lists {}
});

impl ThreeDAxes {
    /// Rotates the view for a mouse drag by (`dx`, `dy`) points (right and down positive):
    /// dragging right turns the box to the right (azimuth decreases), dragging down lowers the
    /// viewpoint, both by [`DRAG_DEGREES_PER_PT`] per point. The azimuth stays in −180 … 180°,
    /// the elevation in −90 … 90°.
    pub fn rotate_by(&mut self, dx: f64, dy: f64) {
        let az = self.azimuth - dx * DRAG_DEGREES_PER_PT;
        self.azimuth = (az + 180.0).rem_euclid(360.0) - 180.0;
        self.elevation = (self.elevation + dy * DRAG_DEGREES_PER_PT).clamp(-90.0, 90.0);
    }

    /// Half extents of the box in box units: (1, depth ratio, height ratio).
    pub fn half_extents(&self) -> [f64; 3] {
        let pos = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
        [1.0, pos(self.depth_ratio), pos(self.height_ratio)]
    }
}

/// Settings of the 3D plot kinds (surface, wireframe, 3D scatter, 3D bars).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceStyle {
    /// Colour faces, lines and symbols by Z with the colour map (under Modifiers); off = the
    /// plot's own fill, line or symbol colour.
    pub color_by_z: bool,
    /// Lines along the grid of a surface and the edges of 3D bars.
    pub mesh: LineStyle,
    /// Strength of the light shading of faces in percent: 0 = flat colours, 100 = faces turned
    /// away from the light are black.
    pub shading: f64,
}

impl Default for SurfaceStyle {
    fn default() -> Self {
        Self {
            color_by_z: true,
            mesh: LineStyle::solid(Color::rgb(0x30, 0x30, 0x30).with_alpha(140), 0.3),
            shading: 50.0,
        }
    }
}

inspectable!(SurfaceStyle, "3D", "Settings of surface, wireframe, 3D scatter and 3D bar plots: colouring by Z, mesh lines and shading. Colours come from the colour map under Modifiers; the camera and box are set in the layer's 3D axes.", {
    essentials ["color_by_z", "shading", "mesh/visible" => "Mesh"]
    props {
        color_by_z: "Colour by Z", "Colour faces, lines and symbols by their Z value with the colour map (under Modifiers). Off: the plot's fill (surfaces, bars), line (wireframes) or symbol colour.", section = Appearance;
        shading: "Shading", "Strength of the light shading of surfaces and bars: 0 % flat colours, 100 % faces turned away from the light are black.", kind = PropKind::percent(0.0, 100.0), section = Appearance;
    }
    children { mesh => "mesh" }
    lists {}
});

impl SurfaceStyle {
    /// Shading strength as a fraction 0 … 1 (stored in percent).
    pub fn shading_fraction(&self) -> f64 {
        if self.shading.is_finite() {
            (self.shading / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_rotation_wraps_and_clamps() {
        let mut t = ThreeDAxes {
            azimuth: -170.0,
            elevation: 80.0,
            ..ThreeDAxes::default()
        };
        t.rotate_by(40.0, 40.0);
        assert!((t.azimuth - 170.0).abs() < 1e-9, "{}", t.azimuth);
        assert_eq!(t.elevation, 90.0);
        t.rotate_by(0.0, -400.0);
        assert_eq!(t.elevation, -90.0);
    }

    #[test]
    fn old_layers_without_3d_settings_load() {
        let t: ThreeDAxes = serde_json::from_str(r#"{"azimuth":10}"#).unwrap();
        assert_eq!(t.azimuth, 10.0);
        assert_eq!(t.elevation, ThreeDAxes::default().elevation);
        assert_eq!(t.half_extents(), [1.0, 1.0, 0.75]);
    }
}
