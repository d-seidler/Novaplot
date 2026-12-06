//! Layout and labelling of a plot's colour scale.
use crate::axis::NumberFormat;
use crate::style::{Font, LineStyle};
use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

/// Where a colour bar sits next to its layer's plot area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorBarPosition {
    /// Right of the plot area, vertical.
    #[default]
    Right,
    /// Below the plot area (and the bottom axis), horizontal.
    Bottom,
    /// Left of the layer.
    Left,
    /// Above the layer.
    Top,
    /// Within the layer at its right edge.
    Inside,
    /// Positioned in points from the layer origin.
    Free,
}

choice_enum!(ColorBarPosition {
    Right => ("right", "Right"),
    Bottom => ("bottom", "Bottom"),
    Left => ("left", "Left"),
    Top => ("top", "Top"),
    Inside => ("inside", "Inside"),
    Free => ("free", "Free"),
});

/// A plot's colour scale. Edge presets reserve space outside the data area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorBar {
    /// Show the bar (only when the plot has a colour column).
    pub visible: bool,
    /// Placement preset or free position.
    pub position: ColorBarPosition,
    /// Title (rich text markup). Empty = the long name of the colour column.
    pub title: String,
    /// Thickness of the bar in points.
    pub width: f64,
    /// Approximate number of labelled ticks.
    pub ticks: i64,
    /// Draw tick marks and their values.
    pub show_ticks: bool,
    /// Number format of tick labels.
    pub number_format: NumberFormat,
    /// Custom length in points. Auto spans the plot area.
    pub length: Option<f64>,
    /// Free position in points relative to the layer origin.
    pub offset_x: f64,
    /// Vertical offset of the free position in points.
    pub offset_y: f64,
    /// Draw a free bar horizontally.
    pub horizontal: bool,
    /// Frame and tick lines.
    pub frame: LineStyle,
    /// Font of tick labels and title.
    pub font: Font,
}

impl Default for ColorBar {
    fn default() -> Self {
        Self {
            visible: true,
            position: ColorBarPosition::Right,
            title: String::new(),
            width: 12.0,
            ticks: 5,
            show_ticks: true,
            number_format: NumberFormat::Auto,
            length: None,
            offset_x: 0.0,
            offset_y: 0.0,
            horizontal: false,
            frame: LineStyle::solid(Color::rgb(0x40, 0x40, 0x40), 0.5),
            font: Font::sized(9.0),
        }
    }
}

inspectable!(ColorBar, "Colour bar", "The scale of a colour-mapped plot: the colour map with value ticks, next to the plot area.", {
    essentials ["visible", "position", "title", "width", "ticks"]
    props {
        visible: "Show", "Draw the colour bar (needs a colour column in Modifiers, or the Z column of a heatmap or contour plot).", section = Appearance;
        position: "Position", "Place the bar on an edge, inside the plot area or at its free position.", section = Layout;
        title: "Title", "Text along the bar. Empty: the long name of the colour column. Supports x^{2}, x_{i} and \\alpha.", section = Appearance;
        width: "Thickness", "Thickness of the colour strip in points (its width when vertical, its height when horizontal).", kind = PropKind::pt(2.0, 60.0), section = Appearance;
        length: "Length", "Length of the gradient in points. Auto spans the plot area.", kind = PropKind::OptFloat { min: 2.0, max: f64::INFINITY, step: 0.1, unit: "pt" }, section = Layout;
        offset_x: "Horizontal offset", "Distance in points from the layer's left edge in free position.", section = Layout;
        offset_y: "Vertical offset", "Distance in points from the layer's top edge in free position.", section = Layout;
        horizontal: "Horizontal", "Draw a freely positioned bar horizontally.", section = Layout;
        show_ticks: "Show ticks", "Show tick marks and value labels.", section = Appearance;
        number_format: "Number format", "How tick values are written.", section = Appearance;
        ticks: "Ticks", "Approximate number of labelled ticks along the bar; the values are rounded to nice numbers.", kind = PropKind::Int { min: 2, max: 20 }, section = Appearance;
    }
    children { frame => "frame", font => "font" }
    lists {}
});

impl ColorBar {
    /// Whether the gradient runs from bottom to top.
    pub fn vertical(&self) -> bool {
        match self.position {
            ColorBarPosition::Bottom | ColorBarPosition::Top => false,
            ColorBarPosition::Free => !self.horizontal,
            _ => true,
        }
    }
}
