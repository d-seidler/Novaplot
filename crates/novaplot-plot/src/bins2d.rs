//! 2D histograms and hexbin plots: how many X/Y pairs fall into rectangular or hexagonal bins.
//!
//! [`histogram2d`] follows numpy's `histogram2d` (equal bins over the data range, the last bin
//! of each direction closed on the right); [`hexbin`] follows matplotlib's `hexbin` (two
//! interleaved lattices of hexagon centres, each point counted in the nearest centre).

use novaplot_core::props::PropKind;
use novaplot_core::{Color, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::LineStyle;

/// Settings of 2D histogram and hexbin plots. Colours come from the colour map in
/// [`crate::graph::Plot::modifiers`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bins2dStyle {
    /// Number of bins along X (hexbin: hexagons across the X range).
    pub bins_x: i64,
    /// Number of bins along Y; 0 = automatic (2D histogram: as along X; hexbin: X bins / √3,
    /// which gives regular hexagons for data as wide as high).
    pub bins_y: i64,
    /// Bins with fewer values than this are not drawn (0 draws empty bins too).
    pub min_count: i64,
    /// Outline of the bins.
    pub edge: LineStyle,
}

impl Default for Bins2dStyle {
    fn default() -> Self {
        Self {
            bins_x: 20,
            bins_y: 0,
            min_count: 1,
            edge: LineStyle {
                visible: false,
                ..LineStyle::solid(Color::WHITE, 0.5)
            },
        }
    }
}

impl Bins2dStyle {
    /// The number of bins (X, Y) of a rectangular 2D histogram.
    pub fn rect_bins(&self) -> (usize, usize) {
        let nx = usize::try_from(self.bins_x).unwrap_or(1).clamp(1, MAX_BINS);
        let ny = match usize::try_from(self.bins_y).unwrap_or(0) {
            0 => nx,
            n => n.min(MAX_BINS),
        };
        (nx, ny)
    }

    /// The grid size (X, Y) of a hexbin plot, as matplotlib's `gridsize`.
    pub fn hex_bins(&self) -> (usize, usize) {
        let nx = usize::try_from(self.bins_x).unwrap_or(1).clamp(1, MAX_BINS);
        let ny = match usize::try_from(self.bins_y).unwrap_or(0) {
            0 => ((nx as f64 / 3f64.sqrt()) as usize).max(1),
            n => n.min(MAX_BINS),
        };
        (nx, ny)
    }
}

inspectable!(Bins2dStyle, "2D bins", "Settings of 2D histograms and hexbin plots: how many X/Y pairs fall into each rectangle or hexagon. Colours, colour range and colour bar are set under Modifiers.", {
    essentials ["bins_x", "bins_y", "min_count"]
    props {
        bins_x: "X bins", "Number of bins along X. Hexbin: number of hexagons across the X range.", kind = PropKind::Int { min: 1, max: 1000 }, section = Appearance;
        bins_y: "Y bins", "Number of bins along Y. 0: automatic (2D histogram: as along X; hexbin: X bins / √3, regular hexagons for data as wide as high).", kind = PropKind::Int { min: 0, max: 1000 }, section = Appearance;
        min_count: "Minimum count", "Bins with fewer values are left empty. 0: empty bins are drawn too, in the start colour of the colour map.", kind = PropKind::Int { min: 0, max: 1_000_000 }, section = Appearance;
    }
    children { edge => "edge" }
    lists {}
});

/// Most bins along one direction.
pub const MAX_BINS: usize = 1000;

/// One bin of a 2D histogram or hexbin plot, in data units.
#[derive(Debug, Clone, PartialEq)]
pub struct BinCell {
    /// Centre of the bin.
    pub center: (f64, f64),
    /// Outline of the bin (4 corners or 6 hexagon vertices, counter-clockwise).
    pub polygon: Vec<(f64, f64)>,
    /// Number of X/Y pairs in the bin.
    pub count: f64,
}

/// Finite X/Y pairs, paired by index.
fn finite_pairs<'a>(xs: &'a [f64], ys: &'a [f64]) -> impl Iterator<Item = (f64, f64)> + 'a {
    xs.iter()
        .zip(ys)
        .map(|(&x, &y)| (x, y))
        .filter(|(x, y)| x.is_finite() && y.is_finite())
}

/// Smallest and largest of `values`.
fn extent(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values.fold(None, |acc, v| match acc {
        None => Some((v, v)),
        Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
    })
}

/// Rectangular 2D histogram of the finite X/Y pairs with `nx` × `ny` equal bins over the data
/// range, as numpy's `histogram2d`: bins are closed on the left, the last bin of each direction
/// on both sides; a range of one value is widened to ± 0.5. Every bin is returned (also empty
/// ones), X bins outer, Y bins inner.
pub fn histogram2d(xs: &[f64], ys: &[f64], nx: usize, ny: usize) -> Vec<BinCell> {
    let (nx, ny) = (nx.max(1), ny.max(1));
    let pts: Vec<(f64, f64)> = finite_pairs(xs, ys).collect();
    let widen = |r: Option<(f64, f64)>| match r {
        Some((a, b)) if b > a => (a, b),
        Some((a, _)) => (a - 0.5, a + 0.5),
        None => (0.0, 1.0),
    };
    let (x0, x1) = widen(extent(pts.iter().map(|p| p.0)));
    let (y0, y1) = widen(extent(pts.iter().map(|p| p.1)));
    let (wx, wy) = ((x1 - x0) / nx as f64, (y1 - y0) / ny as f64);
    let bin =
        |v: f64, lo: f64, w: f64, n: usize| (((v - lo) / w).floor().max(0.0) as usize).min(n - 1);
    let mut counts = vec![0.0; nx * ny];
    for (x, y) in pts {
        counts[bin(x, x0, wx, nx) * ny + bin(y, y0, wy, ny)] += 1.0;
    }
    let edge = |lo: f64, hi: f64, k: usize, n: usize| {
        if k == n {
            hi
        } else {
            lo + (hi - lo) * k as f64 / n as f64
        }
    };
    let mut out = Vec::with_capacity(nx * ny);
    for i in 0..nx {
        let (a, b) = (edge(x0, x1, i, nx), edge(x0, x1, i + 1, nx));
        for j in 0..ny {
            let (c, d) = (edge(y0, y1, j, ny), edge(y0, y1, j + 1, ny));
            out.push(BinCell {
                center: ((a + b) / 2.0, (c + d) / 2.0),
                polygon: vec![(a, c), (b, c), (b, d), (a, d)],
                count: counts[i * ny + j],
            });
        }
    }
    out
}

/// matplotlib's `nonsingular` with expander 0.1: a range of one value is widened by 10 %
/// (± 0.1 around zero).
fn nonsingular(lo: f64, hi: f64) -> (f64, f64) {
    if hi > lo {
        (lo, hi)
    } else if lo == 0.0 {
        (-0.1, 0.1)
    } else {
        (lo - 0.1 * lo.abs(), hi + 0.1 * hi.abs())
    }
}

/// Hexagonal binning of the finite X/Y pairs on a grid of `nx` × `ny` hexagons, as matplotlib's
/// `hexbin` with `gridsize = (nx, ny)`: centres lie on a lattice at (i·sx, j·sy) and a second
/// one shifted by half a step, sx = X range / nx and sy = Y range / ny, and each point counts
/// in the nearer centre of the two candidates (distance with the Y offset weighted by 3). Every
/// hexagon is returned (also empty ones): first lattice, then second, X outer, Y inner.
pub fn hexbin(xs: &[f64], ys: &[f64], nx: usize, ny: usize) -> Vec<BinCell> {
    let (nx, ny) = (nx.max(1), ny.max(1));
    let pts: Vec<(f64, f64)> = finite_pairs(xs, ys).collect();
    let (xmin, xmax) = extent(pts.iter().map(|p| p.0)).unwrap_or((0.0, 0.0));
    let (ymin, ymax) = extent(pts.iter().map(|p| p.1)).unwrap_or((0.0, 0.0));
    let (xmin, xmax) = nonsingular(xmin, xmax);
    let (ymin, ymax) = nonsingular(ymin, ymax);
    let pad = 1e-9 * (xmax - xmin);
    let (xmin, xmax) = (xmin - pad, xmax + pad);
    let sx = (xmax - xmin) / nx as f64;
    let sy = (ymax - ymin) / ny as f64;
    let (nx1, ny1) = (nx + 1, ny + 1);
    let mut first = vec![0.0; nx1 * ny1];
    let mut second = vec![0.0; nx * ny];
    for (x, y) in pts {
        let (ix, iy) = ((x - xmin) / sx, (y - ymin) / sy);
        // numpy rounds half to even.
        let (ix1, iy1) = (ix.round_ties_even(), iy.round_ties_even());
        let (ix2, iy2) = (ix.floor(), iy.floor());
        let d1 = (ix - ix1).powi(2) + 3.0 * (iy - iy1).powi(2);
        let d2 = (ix - ix2 - 0.5).powi(2) + 3.0 * (iy - iy2 - 0.5).powi(2);
        let inside = |i: f64, j: f64, n: usize, m: usize| {
            (0.0..n as f64).contains(&i) && (0.0..m as f64).contains(&j)
        };
        if d1 < d2 {
            if inside(ix1, iy1, nx1, ny1) {
                first[ix1 as usize * ny1 + iy1 as usize] += 1.0;
            }
        } else if inside(ix2, iy2, nx, ny) {
            second[ix2 as usize * ny + iy2 as usize] += 1.0;
        }
    }
    // Vertex offsets of a hexagon in units of (sx, sy / 3), counter-clockwise.
    const HEX: [(f64, f64); 6] = [
        (0.5, -0.5),
        (0.5, 0.5),
        (0.0, 1.0),
        (-0.5, 0.5),
        (-0.5, -0.5),
        (0.0, -1.0),
    ];
    let cell = |cx: f64, cy: f64, count: f64| BinCell {
        center: (cx, cy),
        polygon: HEX
            .iter()
            .map(|(a, b)| (cx + a * sx, cy + b * sy / 3.0))
            .collect(),
        count,
    };
    let mut out = Vec::with_capacity(first.len() + second.len());
    for i in 0..nx1 {
        for j in 0..ny1 {
            let (cx, cy) = (xmin + i as f64 * sx, ymin + j as f64 * sy);
            out.push(cell(cx, cy, first[i * ny1 + j]));
        }
    }
    for i in 0..nx {
        for j in 0..ny {
            let (cx, cy) = (xmin + (i as f64 + 0.5) * sx, ymin + (j as f64 + 0.5) * sy);
            out.push(cell(cx, cy, second[i * ny + j]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven points, worked out by hand with numpy's and matplotlib's rules.
    fn seven() -> (Vec<f64>, Vec<f64>) {
        (
            vec![0.0, 4.0, 1.0, 1.2, 2.0, 2.2, 3.0],
            vec![0.0, 2.0, 0.5, 0.6, 1.0, 1.1, 1.5],
        )
    }

    /// numpy.histogram2d(x, y, bins=2) of the seven points: [[3, 0], [0, 4]] (the points on
    /// the right and top edges count in the last bins).
    #[test]
    fn histogram2d_counts() {
        let (x, y) = seven();
        let cells = histogram2d(&x, &y, 2, 2);
        let counts: Vec<f64> = cells.iter().map(|c| c.count).collect();
        assert_eq!(counts, [3.0, 0.0, 0.0, 4.0]);
        assert_eq!(
            cells[3].polygon,
            [(2.0, 1.0), (4.0, 1.0), (4.0, 2.0), (2.0, 2.0)]
        );
        // NaN pairs are skipped; one value is widened to ± 0.5.
        let one = histogram2d(&[1.0, f64::NAN], &[2.0, 3.0], 1, 1);
        assert_eq!(one[0].count, 1.0);
        assert_eq!(one[0].polygon[0], (0.5, 1.5));
    }

    /// matplotlib hexbin(x, y, gridsize=(2, 2)) of the seven points: sx ≈ 2, sy = 1. (0, 0),
    /// (2, 1), (2.2, 1.1) and (4, 2) lie at or next to centres of the first lattice; (1, 0.5),
    /// (1.2, 0.6) and (3, 1.5) at centres of the second (ties of round() go to even, (3, 1.5)
    /// has d1 = 1 against d2 ≈ 0).
    #[test]
    fn hexbin_counts_of_seven_points() {
        let (x, y) = seven();
        let cells = hexbin(&x, &y, 2, 2);
        assert_eq!(cells.len(), 3 * 3 + 2 * 2);
        let total: f64 = cells.iter().map(|c| c.count).sum();
        assert_eq!(total, 7.0);
        let count_at = |cx: f64, cy: f64| {
            cells
                .iter()
                .find(|c| (c.center.0 - cx).abs() < 1e-6 && (c.center.1 - cy).abs() < 1e-9)
                .map(|c| c.count)
                .unwrap()
        };
        assert_eq!(count_at(0.0, 0.0), 1.0);
        assert_eq!(count_at(2.0, 1.0), 2.0);
        assert_eq!(count_at(4.0, 2.0), 1.0);
        assert_eq!(count_at(1.0, 0.5), 2.0);
        assert_eq!(count_at(3.0, 1.5), 1.0);
        // A hexagon is sx wide and 2·sy/3 high.
        let h = &cells[0].polygon;
        let w = h.iter().map(|p| p.0).fold(f64::MIN, f64::max)
            - h.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        let ht = h.iter().map(|p| p.1).fold(f64::MIN, f64::max)
            - h.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        assert!((w - 2.0).abs() < 1e-6 && (ht - 2.0 / 3.0).abs() < 1e-9);
    }

    /// Grid sizes: automatic Y bins as matplotlib (int(nx / √3)) and numpy (same as X).
    #[test]
    fn grid_sizes() {
        let s = Bins2dStyle::default();
        assert_eq!(s.rect_bins(), (20, 20));
        assert_eq!(s.hex_bins(), (20, 11));
        let s = Bins2dStyle {
            bins_x: 0,
            bins_y: 5,
            ..Bins2dStyle::default()
        };
        assert_eq!((s.rect_bins(), s.hex_bins()), ((1, 5), (1, 5)));
    }
}
