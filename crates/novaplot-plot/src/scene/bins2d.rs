//! 2D histograms and hexbin plots: the bins of [`crate::bins2d`], filled with the colour map
//! colour of their count.

use std::collections::HashMap;

use novaplot_render::kurbo::{BezPath, Cap, Point};
use novaplot_render::{ObjectId, Primitive};

use super::axes::AxisMap;
use super::{push_fill, push_line};
use crate::bins2d::{BinCell, hexbin, histogram2d};
use crate::graph::{Plot, PlotKind};

/// The bins of a 2D histogram or hexbin plot that are drawn (at least the minimum count).
#[derive(Debug, Clone)]
pub(super) struct BinData {
    /// Drawn bins in data units.
    pub cells: Vec<BinCell>,
}

impl BinData {
    /// Bins the X/Y pairs of `plot` (a 2D histogram or hexbin plot).
    pub fn new(plot: &Plot, xs: &[f64], ys: &[f64]) -> Self {
        let st = &plot.bins2d;
        let mut cells = if plot.kind == PlotKind::Hexbin {
            let (nx, ny) = st.hex_bins();
            hexbin(xs, ys, nx, ny)
        } else {
            let (nx, ny) = st.rect_bins();
            histogram2d(xs, ys, nx, ny)
        };
        let min = st.min_count.max(0) as f64;
        // Without any value there is nothing to count (not even empty bins).
        if cells.iter().all(|c| c.count == 0.0) {
            cells.clear();
        }
        cells.retain(|c| c.count >= min);
        Self { cells }
    }

    /// The counts of the drawn bins (the values the colour map and colour bar span).
    pub fn counts(&self) -> Vec<f64> {
        self.cells.iter().map(|c| c.count).collect()
    }

    /// Points the axis ranges must include: the corners of the drawn bins.
    pub fn extent_points(&self) -> Vec<(f64, f64)> {
        self.cells
            .iter()
            .flat_map(|c| c.polygon.iter().copied())
            .collect()
    }
}

/// Draws the bins of `plot`, one fill per colour, and their outlines.
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    plot: &Plot,
    bins: &BinData,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let m = &plot.modifiers;
    let Some(range) = m.color_range(&bins.counts()) else {
        return;
    };
    let mut fills: Vec<(novaplot_core::Color, BezPath)> = Vec::new();
    let mut index: HashMap<[u8; 4], usize> = HashMap::new();
    let mut edges = BezPath::new();
    for cell in &bins.cells {
        let pts: Vec<Point> = cell
            .polygon
            .iter()
            .map(|(a, b)| Point::new(x.to_pt(*a), y.to_pt(*b)))
            .collect();
        if pts.len() < 3 || !pts.iter().all(|p| p.is_finite()) {
            continue;
        }
        let Some(c) = m.color_of(cell.count, range) else {
            continue;
        };
        let k = *index.entry([c.r, c.g, c.b, c.a]).or_insert_with(|| {
            fills.push((c, BezPath::new()));
            fills.len() - 1
        });
        let mut poly = super::polyline(&pts);
        poly.close_path();
        fills[k].1.extend(poly.elements().iter().copied());
        edges.extend(poly);
    }
    for (c, path) in fills {
        push_fill(out, path, c, id);
    }
    push_line(out, edges, &plot.bins2d.edge, Cap::Butt, id);
}
