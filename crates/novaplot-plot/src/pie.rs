//! Pie and donut charts.
//!
//! A pie plot takes its slice values from the Y column and the slice names from the X column
//! (texts or numbers; without an X column 1, 2, …). Rows with a missing, zero or negative
//! value make no slice. Slices smaller than [`PieStyle::other_threshold`] percent of the
//! total are combined into one "Other" slice at the end. A donut is a pie with a hole of
//! [`PieStyle::hole`] percent of the radius.
//!
//! A Cartesian layer with a visible pie or donut plot is drawn as a pie chart: the first such
//! plot fills the plot area, the axes are not drawn, and the legend lists the slices.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::polar::AngleDirection;
use crate::style::{Font, LineStyle};

/// Where the slice labels of a pie chart sit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PieLabelPosition {
    /// Outside the circle, connected to their slice by a leader line.
    #[default]
    Outside,
    /// Inside the slices.
    Inside,
}

choice_enum!(PieLabelPosition {
    Outside => ("outside", "Outside (leader lines)"),
    Inside => ("inside", "Inside"),
});

/// Settings of pie and donut plots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PieStyle {
    /// Page direction where the first slice starts, in degrees counter-clockwise from the right.
    pub start: f64,
    /// Direction in which the slices follow each other.
    pub direction: AngleDirection,
    /// Radius of the hole of a donut in percent of the outer radius (donut plots only).
    pub hole: f64,
    /// Numbers of the slices pulled out of the pie (1 = first slice), separated by commas or
    /// spaces.
    pub explode: String,
    /// How far exploded slices are pulled out, in percent of the radius.
    pub explode_distance: f64,
    /// Slices below this share of the total in percent are combined into one slice (0 = off).
    pub other_threshold: f64,
    /// Name of the combined slice.
    pub other_label: String,
    /// Outline of the slices.
    pub edge: LineStyle,
    /// Write the slice names.
    pub show_names: bool,
    /// Write the percentage of each slice.
    pub show_percent: bool,
    /// Write the value of each slice.
    pub show_values: bool,
    /// Inside the slices or outside with leader lines.
    pub label_position: PieLabelPosition,
    /// Distance of outside labels from the circle in points.
    pub label_offset: f64,
    /// Decimal places of the percentages.
    pub percent_decimals: i64,
    /// Significant digits of the values.
    pub value_digits: i64,
    /// Leader lines from the slices to outside labels.
    pub leader: LineStyle,
    /// Font of the labels.
    pub font: Font,
}

impl Default for PieStyle {
    fn default() -> Self {
        Self {
            start: 90.0,
            direction: AngleDirection::Clockwise,
            hole: 50.0,
            explode: String::new(),
            explode_distance: 10.0,
            other_threshold: 0.0,
            other_label: "Other".into(),
            edge: LineStyle::solid(Color::WHITE, 1.0),
            show_names: true,
            show_percent: true,
            show_values: false,
            label_position: PieLabelPosition::Outside,
            label_offset: 12.0,
            percent_decimals: 1,
            value_digits: 3,
            leader: LineStyle::solid(Color::rgb(0x60, 0x60, 0x60), 0.75),
            font: Font::sized(9.0),
        }
    }
}

inspectable!(PieStyle, "Pie", "Settings of pie and donut plots: slice order, exploded slices, the combined 'Other' slice and the slice labels. The Y column holds the slice values, the X column the slice names.", {
    essentials ["start", "direction", "hole", "explode", "show_names", "show_percent"]
    props {
        start: "Start angle", "Where the first slice starts, in degrees counter-clockwise from the right: 90 = top.", kind = PropKind::DEGREES, group = "Slices", section = Appearance;
        direction: "Direction", "Order of the slices: clockwise (usual) or counter-clockwise.", group = "Slices", section = Appearance;
        hole: "Hole", "Donut plots: radius of the hole in percent of the outer radius.", kind = PropKind::percent(0.0, 95.0), group = "Slices", section = Appearance;
        explode: "Exploded slices", "Numbers of the slices pulled out of the pie (1 = first slice), e.g. 1, 3.", group = "Slices", section = Appearance;
        explode_distance: "Explode distance", "How far exploded slices are pulled out, in percent of the radius.", kind = PropKind::percent(0.0, 50.0), group = "Slices", section = Appearance;
        other_threshold: "Group below", "Slices smaller than this share of the total (in percent) are combined into one slice at the end. 0: off.", kind = PropKind::percent(0.0, 50.0), group = "Slices", section = Appearance;
        other_label: "Other name", "Name of the combined slice of small values.", group = "Slices", section = Appearance;
        show_names: "Names", "Write the slice names (from the X column).", group = "Labels", section = Appearance;
        show_percent: "Percentages", "Write the share of each slice in percent.", group = "Labels", section = Appearance;
        show_values: "Values", "Write the value of each slice.", group = "Labels", section = Appearance;
        label_position: "Position", "Labels inside the slices, or outside the circle with a leader line to their slice.", group = "Labels", section = Appearance;
        label_offset: "Distance", "Distance of outside labels from the circle.", kind = PropKind::pt(0.0, 100.0), group = "Labels", section = Appearance;
        percent_decimals: "Percent decimals", "Decimal places of the percentages.", kind = PropKind::Int { min: 0, max: 6 }, group = "Labels", section = Appearance;
        value_digits: "Value digits", "Significant digits of the values.", kind = PropKind::Int { min: 1, max: 12 }, group = "Labels", section = Appearance;
    }
    children { edge => "edge", leader => "leader", font => "font" }
    lists {}
});

/// One slice of a pie chart.
#[derive(Debug, Clone, PartialEq)]
pub struct PieSlice {
    /// Row of the slice's value, or `None` for the combined "Other" slice.
    pub row: Option<usize>,
    /// Slice name.
    pub name: String,
    /// Slice value (the sum of the combined values for "Other").
    pub value: f64,
    /// Share of the total (0 … 1).
    pub fraction: f64,
    /// Where the slice starts, in degrees from the start angle along the direction.
    pub from: f64,
    /// Angle the slice spans in degrees (`fraction × 360`).
    pub sweep: f64,
    /// The slice is pulled out of the pie.
    pub exploded: bool,
}

impl PieStyle {
    /// The slice numbers (1-based) listed in [`PieStyle::explode`].
    pub fn exploded_slices(&self) -> Vec<usize> {
        self.explode
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter_map(|s| s.trim().parse::<usize>().ok())
            .collect()
    }

    /// The slices of values `values` named `names` (row `i` names value `i`): positive
    /// finite values in row order, slices below the threshold combined at the end. The sweeps
    /// add up to 360°.
    pub fn slices(&self, values: &[f64], names: &[String]) -> Vec<PieSlice> {
        let rows: Vec<usize> = (0..values.len())
            .filter(|&i| values[i].is_finite() && values[i] > 0.0)
            .collect();
        let total: f64 = rows.iter().map(|&i| values[i]).sum();
        if !(total > 0.0 && total.is_finite()) {
            return Vec::new();
        }
        let threshold = if self.other_threshold.is_finite() {
            self.other_threshold.max(0.0) / 100.0
        } else {
            0.0
        };
        let (keep, small): (Vec<usize>, Vec<usize>) =
            rows.iter().partition(|&&i| values[i] / total >= threshold);
        let mut parts: Vec<(Option<usize>, String, f64)> = keep
            .iter()
            .map(|&i| {
                let name = names.get(i).cloned().unwrap_or_else(|| (i + 1).to_string());
                (Some(i), name, values[i])
            })
            .collect();
        // A single small slice stays itself.
        match small.len() {
            0 => {}
            1 => {
                let i = small[0];
                let name = names.get(i).cloned().unwrap_or_else(|| (i + 1).to_string());
                parts.push((Some(i), name, values[i]));
            }
            _ => {
                let sum = small.iter().map(|&i| values[i]).sum();
                parts.push((None, self.other_label.clone(), sum));
            }
        }
        let exploded = self.exploded_slices();
        let mut from = 0.0;
        parts
            .into_iter()
            .enumerate()
            .map(|(k, (row, name, value))| {
                let fraction = value / total;
                let sweep = fraction * 360.0;
                let s = PieSlice {
                    row,
                    name,
                    value,
                    fraction,
                    from,
                    sweep,
                    exploded: exploded.contains(&(k + 1)),
                };
                from += sweep;
                s
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("S{i}")).collect()
    }

    #[test]
    fn slices_are_proportional_and_close_the_circle() {
        let style = PieStyle {
            explode: "2".into(),
            ..PieStyle::default()
        };
        let s = style.slices(&[1.0, 2.0, f64::NAN, -3.0, 1.0], &names(5));
        assert_eq!(s.len(), 3);
        assert_eq!(
            s.iter().map(|s| s.row).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(4)]
        );
        assert_eq!(s[0].sweep, 90.0);
        assert_eq!(s[1].sweep, 180.0);
        assert_eq!(s[2].from, 270.0);
        assert!((s.iter().map(|s| s.sweep).sum::<f64>() - 360.0).abs() < 1e-9);
        assert!(!s[0].exploded && s[1].exploded);
    }

    #[test]
    fn small_slices_are_grouped() {
        let style = PieStyle {
            other_threshold: 5.0,
            ..PieStyle::default()
        };
        let s = style.slices(&[50.0, 46.0, 2.0, 2.0], &names(4));
        assert_eq!(s.len(), 3);
        assert_eq!(
            (s[2].row, s[2].name.as_str(), s[2].value),
            (None, "Other", 4.0)
        );
        assert!((s[2].fraction - 0.04).abs() < 1e-12);
        // A single small slice is not renamed.
        let s = style.slices(&[50.0, 48.0, 2.0], &names(3));
        assert_eq!(s[2].name, "S2");
        assert!(style.slices(&[0.0, f64::NAN], &names(2)).is_empty());
    }
}
