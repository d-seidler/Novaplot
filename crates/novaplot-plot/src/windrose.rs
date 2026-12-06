//! Wind roses.
//!
//! A wind rose plot reads directions in degrees from the X column (0 = north, increasing
//! clockwise, as wind directions are given) and speeds from the Y column. The directions are
//! binned into [`WindRoseStyle::sectors`] sectors centred on north, east, …, the speeds into
//! speed classes. Each sector is drawn as a bar of stacked rings, one per speed class (slowest
//! inside), whose length is the share (or count) of the observations.
//!
//! A Cartesian layer with a visible wind rose plot is drawn as a wind rose with the polar
//! geometry of [`crate::scene::PolarMap`]: the first such plot fills the plot area, and the
//! legend lists the speed classes.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::axis::Scale;
use crate::colormap::ColorMap;
use crate::polar::AngleDirection;
use crate::style::{Font, LineStyle};

/// What the bar lengths of a wind rose show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindRoseScale {
    /// Share of all observations in percent.
    #[default]
    Percent,
    /// Number of observations.
    Count,
}

choice_enum!(WindRoseScale {
    Percent => ("percent", "Percent of observations"),
    Count => ("count", "Number of observations"),
});

/// Settings of wind rose plots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindRoseStyle {
    /// Number of direction sectors (the first one centred on north).
    pub sectors: i64,
    /// Upper bounds of the speed classes, separated by commas or spaces; empty = automatic.
    /// The last class has no upper bound.
    pub speed_bins: String,
    /// Bar lengths as percent or counts.
    pub scale: WindRoseScale,
    /// Width of a sector bar in percent of the sector.
    pub width: f64,
    /// Colour map of the speed classes (slowest = start of the map).
    pub colormap: ColorMap,
    /// Page direction of north, in degrees counter-clockwise from the right.
    pub start: f64,
    /// Direction in which the angles increase on the page.
    pub direction: AngleDirection,
    /// Outline of the sector bars.
    pub edge: LineStyle,
    /// Rings and spokes.
    pub grid: LineStyle,
    /// Outer circle.
    pub frame: LineStyle,
    /// Write N, NE, E, … around the circle.
    pub compass_labels: bool,
    /// Write the ring values.
    pub ring_labels: bool,
    /// Font of the labels.
    pub font: Font,
}

impl Default for WindRoseStyle {
    fn default() -> Self {
        Self {
            sectors: 16,
            speed_bins: String::new(),
            scale: WindRoseScale::Percent,
            width: 90.0,
            colormap: ColorMap::Viridis,
            start: 90.0,
            direction: AngleDirection::Clockwise,
            edge: LineStyle::solid(Color::WHITE, 0.5),
            grid: LineStyle::solid(Color::rgb(0xb0, 0xb0, 0xb0), 0.5),
            frame: LineStyle::solid(Color::rgb(0x40, 0x40, 0x40), 1.0),
            compass_labels: true,
            ring_labels: true,
            font: Font::sized(9.0),
        }
    }
}

inspectable!(WindRoseStyle, "Wind rose", "Settings of wind rose plots: the X column holds directions in degrees (0 = north, clockwise), the Y column speeds. Directions are binned into sectors, speeds into classes stacked from the centre.", {
    essentials ["sectors", "speed_bins", "scale", "colormap"]
    props {
        sectors: "Sectors", "Number of direction sectors; the first is centred on north (16 gives N, NNE, NE, …).", kind = PropKind::Int { min: 4, max: 72 }, group = "Bins", section = Data;
        speed_bins: "Speed classes", "Upper bounds of the speed classes, e.g. 2, 4, 6, 8 (the last class is everything above). Empty: about five round classes.", group = "Bins", section = Data;
        scale: "Bar length", "Share of all observations in percent, or their number.", group = "Bins", section = Data;
        width: "Bar width", "Width of a sector bar in percent of the sector.", kind = PropKind::percent(10.0, 100.0), group = "Bars", section = Appearance;
        colormap: "Colour map", "Colours of the speed classes, slowest at the start of the map.", group = "Bars", section = Appearance;
        start: "North", "Page direction of north, in degrees counter-clockwise from the right: 90 = up.", kind = PropKind::DEGREES, group = "Orientation", section = Layout;
        direction: "Direction", "Clockwise (compass) or counter-clockwise.", group = "Orientation", section = Layout;
        compass_labels: "Compass labels", "Write N, NE, E, … around the circle.", group = "Labels", section = Appearance;
        ring_labels: "Ring labels", "Write the values of the rings.", group = "Labels", section = Appearance;
    }
    children { edge => "edge", grid => "grid", frame => "frame", font => "font" }
    lists {}
});

impl WindRoseStyle {
    /// Number of sectors, at least 1.
    pub fn sector_count(&self) -> usize {
        usize::try_from(self.sectors).unwrap_or(16).clamp(1, 360)
    }

    /// Upper bounds of the speed classes for speeds `speeds`: the listed values (ascending,
    /// positive), or about five round values over the speed range. `k` bounds give `k + 1`
    /// classes, the last one open.
    pub fn speed_edges(&self, speeds: &[f64]) -> Vec<f64> {
        let mut edges: Vec<f64> = self
            .speed_bins
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        if edges.is_empty() {
            let hi = speeds
                .iter()
                .filter(|v| v.is_finite())
                .fold(0.0, |a: f64, &b| a.max(b));
            if hi > 0.0 {
                let t = crate::ticks::compute_ticks(Scale::Linear, 0.0, hi, None, 0, 5);
                edges = t
                    .major
                    .into_iter()
                    .filter(|v| *v > 0.0 && *v < hi)
                    .collect();
            }
        }
        edges.sort_by(f64::total_cmp);
        edges.dedup();
        edges
    }
}

/// Sector of direction `deg` (degrees, 0 = north) among `n` sectors centred on 0, 360/n, ….
pub fn sector_of(deg: f64, n: usize) -> Option<usize> {
    if !deg.is_finite() || n == 0 {
        return None;
    }
    let w = 360.0 / n as f64;
    let k = ((deg.rem_euclid(360.0) + w / 2.0) / w).floor() as usize;
    Some(k % n)
}

/// Speed class of `speed` for class bounds `edges`: the number of bounds at or below it.
pub fn class_of(speed: f64, edges: &[f64]) -> Option<usize> {
    speed
        .is_finite()
        .then(|| edges.iter().take_while(|&&e| e <= speed).count())
}

/// Observations per sector and speed class: `counts[sector][class]` for `n` sectors and the
/// class bounds `edges` (`edges.len() + 1` classes). Rows with a missing direction or speed
/// are left out.
pub fn bin(directions: &[f64], speeds: &[f64], n: usize, edges: &[f64]) -> Vec<Vec<usize>> {
    let mut counts = vec![vec![0; edges.len() + 1]; n];
    for (&d, &s) in directions.iter().zip(speeds) {
        if let (Some(k), Some(c)) = (sector_of(d, n), class_of(s, edges)) {
            counts[k][c] += 1;
        }
    }
    counts
}

/// Compass name of direction `deg` if it is a multiple of 22.5° (N, NNE, NE, …), else the
/// angle with a degree sign.
pub fn compass_name(deg: f64) -> String {
    const NAMES: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let d = deg.rem_euclid(360.0);
    let k = d / 22.5;
    if (k - k.round()).abs() < 1e-9 {
        NAMES[(k.round() as usize) % 16].to_owned()
    } else {
        format!("{}°", (d * 10.0).round() / 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors_are_centred_on_north() {
        assert_eq!(sector_of(0.0, 4), Some(0));
        assert_eq!(sector_of(44.9, 4), Some(0));
        assert_eq!(sector_of(45.0, 4), Some(1));
        assert_eq!(sector_of(359.0, 4), Some(0));
        assert_eq!(sector_of(-90.0, 4), Some(3));
        assert_eq!(sector_of(f64::NAN, 4), None);
        assert_eq!(class_of(0.0, &[2.0, 4.0]), Some(0));
        assert_eq!(class_of(2.0, &[2.0, 4.0]), Some(1));
        assert_eq!(class_of(9.0, &[2.0, 4.0]), Some(2));
        assert_eq!(compass_name(225.0), "SW");
        assert_eq!(compass_name(10.0), "10°");
    }

    #[test]
    fn automatic_classes_are_round() {
        let s = WindRoseStyle::default();
        assert_eq!(s.speed_edges(&[0.5, 9.3]), [2.0, 4.0, 6.0, 8.0]);
        let s = WindRoseStyle {
            speed_bins: "5; 1 3".into(),
            ..s
        };
        assert_eq!(s.speed_edges(&[]), [1.0, 3.0, 5.0]);
    }
}
