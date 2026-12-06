//! Waterfall layout of a layer: each plot shifted by a fixed step against the previous one.
//!
//! With [`Waterfall::enabled`], the k-th visible plot of a Cartesian layer (k = 0, 1, …) is
//! drawn shifted by k × the X offset and k × the Y offset. Offsets are in data units or in
//! percent of the span of the unshifted data of all plots. The optional fill covers the area
//! under each curve down to its shifted baseline (the lowest Y value of all plots, shifted
//! like the curve), so the curves behind it are hidden. By default the first plot is in front:
//! the plots are drawn last to first, so each curve and its fill cover the ones behind it.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::colormap::ColorMap;
use crate::graph::{Layer, Plot};
use crate::style::FillStyle;

/// Unit of the waterfall offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OffsetUnit {
    /// Percent of the span of the data (before shifting).
    #[default]
    Percent,
    /// Data units of the X and Y axes.
    Data,
}

choice_enum!(OffsetUnit {
    Percent => ("percent", "% of the data range"),
    Data => ("data", "Data units"),
});

/// Waterfall settings of a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Waterfall {
    /// Shift the plots against each other.
    pub enabled: bool,
    /// Unit of the offsets.
    pub unit: OffsetUnit,
    /// Shift of each plot against the previous one along X.
    pub x_offset: f64,
    /// Shift of each plot against the previous one along Y.
    pub y_offset: f64,
    /// The first plot is in front (drawn last); otherwise the last plot is in front.
    pub first_in_front: bool,
    /// Fill under each curve, hiding the curves behind it.
    pub fill: FillStyle,
    /// Take the fill colour from the curve (with the alpha of the fill colour).
    pub fill_from_curve: bool,
    /// Colour the curves from a colour map, first to last.
    pub color_curves: bool,
    /// Colour map of the curves.
    pub colormap: ColorMap,
    /// Run the colour map backwards.
    pub reverse: bool,
}

impl Default for Waterfall {
    fn default() -> Self {
        Self {
            enabled: false,
            unit: OffsetUnit::Percent,
            x_offset: 5.0,
            y_offset: 10.0,
            first_in_front: true,
            fill: FillStyle {
                visible: false,
                color: Color::WHITE.with_alpha(230),
            },
            fill_from_curve: false,
            color_curves: false,
            colormap: ColorMap::Viridis,
            reverse: false,
        }
    }
}

inspectable!(Waterfall, "Waterfall", "Shifts each plot of the layer by a fixed step against the previous one, like spectra stacked one behind the other. Optionally fills under each curve to hide the ones behind it, and colours the curves from a colour map.", {
    essentials ["enabled", "x_offset", "y_offset", "fill_from_curve", "color_curves"]
    props {
        enabled: "Waterfall", "Shift the k-th plot of the layer by k times the offsets (the first plot stays in place).", section = Appearance;
        unit: "Offset unit", "Offsets in percent of the span of the data (before shifting), or in data units of the axes.", group = "Offsets", section = Layout;
        x_offset: "X offset", "Shift of each plot against the previous one along X (negative: to the left).", kind = PropKind::Float { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 1.0, unit: "" }, group = "Offsets", section = Layout;
        y_offset: "Y offset", "Shift of each plot against the previous one along Y (negative: down).", kind = PropKind::Float { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 1.0, unit: "" }, group = "Offsets", section = Layout;
        first_in_front: "First in front", "The first plot is in front and covers the ones behind it (drawn last). Off: the last plot is in front.", group = "Offsets", section = Layout;
        fill_from_curve: "Fill in curve colour", "Fill under each curve in its own colour, with the transparency of the fill colour.", group = "Fill", section = Appearance;
        color_curves: "Colour map", "Colour the curves from the colour map, from the first plot to the last.", group = "Colour", section = Appearance;
        colormap: "Map", "Colour map the curves take their colours from, first plot at its start. Used only when Colour map is on.", group = "Colour", section = Appearance;
        reverse: "Reverse", "Run the colour map backwards.", group = "Colour", section = Appearance;
    }
    children { fill => "fill" }
    lists {}
});

impl Waterfall {
    /// Shift `(dx, dy)` in data units per plot step, for unshifted data spanning `x_span` and
    /// `y_span`.
    pub fn step(&self, x_span: f64, y_span: f64) -> (f64, f64) {
        let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
        match self.unit {
            OffsetUnit::Data => (fin(self.x_offset), fin(self.y_offset)),
            OffsetUnit::Percent => (
                fin(self.x_offset * x_span / 100.0),
                fin(self.y_offset * y_span / 100.0),
            ),
        }
    }
}

impl Layer {
    /// Position of plot `index` among the visible plots of the layer, and their number (the
    /// waterfall step and the place on the curve colour map).
    pub fn visible_rank(&self, index: usize) -> (usize, usize) {
        let k = self.plots[..index.min(self.plots.len())]
            .iter()
            .filter(|p| p.visible)
            .count();
        (k, self.plots.iter().filter(|p| p.visible).count())
    }

    /// Plot `index` with the colours it is drawn in: from the waterfall colour map when that
    /// is on, else unchanged.
    pub fn drawn_plot(&self, index: usize) -> Plot {
        let mut p = self.plots[index].clone();
        let w = &self.waterfall;
        if w.enabled && w.color_curves {
            let (k, n) = self.visible_rank(index);
            let t = if n > 1 {
                k as f64 / (n - 1) as f64
            } else {
                0.0
            };
            let c = w.colormap.sample(if w.reverse { 1.0 - t } else { t });
            p.line.color = c.with_alpha(p.line.color.a);
            p.symbol.fill = c.with_alpha(p.symbol.fill.a);
            p.symbol.edge = c.with_alpha(p.symbol.edge.a);
            p.fill.color = c.with_alpha(p.fill.color.a);
        }
        p
    }
}
