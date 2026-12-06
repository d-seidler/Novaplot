//! Vector field and streamline plots.
//!
//! A vector plot draws an arrow at every X/Y position. The arrow comes from two further
//! columns of the Y sheet, [`crate::Plot::u_column`] and [`crate::Plot::v_column`]: either an
//! angle (degrees, counter-clockwise from the +X direction on the page) and a magnitude
//! (XYAM), or the X and Y components in data units (XYXY). Arrow lengths are scaled
//! so that the longest arrow is about one grid spacing long (times
//! [`VectorStyle::length_scale`]); arrows can be coloured by magnitude with the colour map.
//!
//! A streamline plot draws the lines a particle would follow in a vector field given on a
//! regular X/Y grid, evenly spaced, with arrow marks along them.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

/// How the two vector columns are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VectorMode {
    /// U is the angle in degrees (counter-clockwise from +X on the page), V the magnitude.
    #[default]
    AngleMagnitude,
    /// U and V are the X and Y components in data units.
    Components,
}

choice_enum!(VectorMode {
    AngleMagnitude => ("angle_magnitude", "Angle and magnitude (XYAM)"),
    Components => ("components", "dX and dY (XYXY)"),
});

/// Which point of the arrow sits at the data position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VectorAnchor {
    /// The tail.
    #[default]
    Tail,
    /// The middle.
    Center,
    /// The tip.
    Head,
}

choice_enum!(VectorAnchor {
    Tail => ("tail", "Tail"),
    Center => ("center", "Centre"),
    Head => ("head", "Head"),
});

/// Settings of vector and streamline plots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VectorStyle {
    /// How the U and V columns are read.
    pub mode: VectorMode,
    /// Arrow position relative to the data point.
    pub anchor: VectorAnchor,
    /// Arrow length factor in percent: 100 makes the longest arrow one grid spacing long.
    pub length_scale: f64,
    /// Length of the arrow heads in points.
    pub head_size: f64,
    /// Line width of arrows and streamlines in points.
    pub line_width: f64,
    /// Colour when not coloured by magnitude.
    pub color: Color,
    /// Colour arrows and streamlines by magnitude with the colour map (with a colour bar).
    pub color_by_magnitude: bool,
    /// Distance between neighbouring streamlines in points.
    pub spacing: f64,
    /// Distance between arrow marks along a streamline in points (0: none).
    pub arrow_spacing: f64,
}

impl Default for VectorStyle {
    fn default() -> Self {
        Self {
            mode: VectorMode::AngleMagnitude,
            anchor: VectorAnchor::Tail,
            length_scale: 100.0,
            head_size: 5.0,
            line_width: 0.8,
            color: Color::rgb(0x20, 0x40, 0x80),
            color_by_magnitude: true,
            spacing: 18.0,
            arrow_spacing: 90.0,
        }
    }
}

inspectable!(VectorStyle, "Vectors", "Settings of vector field and streamline plots. X and Y give the positions; the U and V columns of the plot give the vectors.", {
    essentials ["mode", "length_scale", "head_size", "color", "color_by_magnitude"]
    props {
        mode: "Vector data", "What U and V mean: angle and magnitude, or X and Y components. Angle and magnitude: U is the angle in degrees (counter-clockwise from the +X direction), V the magnitude. dX and dY: U and V are the X and Y components in data units.", section = Appearance;
        anchor: "Position", "Which point of the arrow sits at the data position: its tail, its middle or its tip.", group = "Arrows", section = Appearance;
        length_scale: "Length scale", "Arrow length factor: at 100 % the longest arrow is about one grid spacing long; the others are shorter in proportion to their magnitude.", kind = PropKind::percent(1.0, 1000.0), group = "Arrows", section = Appearance;
        head_size: "Head size", "Length of the arrow heads (never more than 40 % of an arrow's length). Also the size of the arrow marks on streamlines.", kind = PropKind::pt(0.0, 50.0), group = "Arrows", section = Appearance;
        line_width: "Line width", "Width of the arrow shafts and streamlines.", kind = PropKind::pt(0.1, 10.0), group = "Arrows", section = Appearance;
        color: "Colour", "Colour of arrows and streamlines when they are not coloured by magnitude.", group = "Colour", section = Appearance;
        color_by_magnitude: "Colour by magnitude", "Colour arrows and streamlines by the vector magnitude with the colour map under Modifiers, and show a colour bar.", group = "Colour", section = Appearance;
        spacing: "Streamline spacing", "Streamline plots: distance between neighbouring streamlines.", kind = PropKind::pt(4.0, 200.0), group = "Streamlines", section = Appearance;
        arrow_spacing: "Arrow spacing", "Streamline plots: distance between the arrow marks along a streamline (0: none).", kind = PropKind::pt(0.0, 1000.0), group = "Streamlines", section = Appearance;
    }
    children {}
    lists {}
});
