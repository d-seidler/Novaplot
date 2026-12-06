//! Heatmap and contour plots: the Z column over a regular X/Y grid.
//!
//! The X and Y columns must form a rectilinear grid: every X value with every Y value, rows in
//! any order (missing cells are NaN and stay blank). Contour lines come from marching squares
//! on the grid cells, saddle cells resolved by the mean of their four corners (the value at
//! the cell centre). The filled bands are built per cell from the same crossing points and
//! chords, so bands and lines match exactly and the bands of a cell cover it without gaps.

use std::collections::HashMap;

use novaplot_core::Color;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape};
use novaplot_render::{ObjectId, Primitive};
use novaplot_text::{Anchor, measure};

use super::axes::{AxisMap, format_sig};
use super::{draw_text, polyline, push_fill, push_line, text_style};
use crate::graph::{ContourLineColor, HeatmapSmoothing, Plot, PlotKind};

/// A point in data coordinates.
type XY = (f64, f64);

/// Z values on a rectilinear grid.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Grid {
    /// Distinct X values, ascending.
    pub xs: Vec<f64>,
    /// Distinct Y values, ascending.
    pub ys: Vec<f64>,
    /// Z at `(xs[i], ys[j])` at index `j * xs.len() + i`; NaN = missing.
    pub z: Vec<f64>,
}

/// Why XYZ data cannot be drawn as a grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GridError {
    /// No Z column, or it has no values.
    NoZ,
    /// Fewer than two distinct X or Y values.
    TooFew,
    /// The points do not share X and Y values (scattered XYZ data).
    Irregular,
}

impl GridError {
    /// The warning shown in the plot area.
    pub fn message(self, kind: PlotKind) -> String {
        let what = match kind {
            PlotKind::Heatmap => "Heatmap",
            PlotKind::Image => "Image",
            PlotKind::Streamline => "Streamlines",
            PlotKind::Surface => "Surface",
            PlotKind::Wireframe => "Wireframe",
            PlotKind::Bars3D => "3D bars",
            PlotKind::PolarMap => "Polar map",
            _ => "Contour",
        };
        if kind == PlotKind::Kde2D {
            return "2D KDE: needs at least 3 X/Y pairs, not all on one line".to_owned();
        }
        if kind == PlotKind::Streamline && self == GridError::NoZ {
            return format!("{what}: no U or V column");
        }
        match self {
            GridError::NoZ => format!("{what}: no Z column"),
            GridError::TooFew => format!("{what}: needs at least 2 × 2 grid points"),
            GridError::Irregular => {
                format!("{what}: X/Y data is not on a regular grid (every X with every Y)")
            }
        }
    }
}

/// The distinct values of `values`, ascending; values closer than a relative 1e-9 of the
/// largest magnitude to the first of their group count as that one.
fn distinct(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = values.collect();
    // Values equal under `total_cmp` have the same bits, so an unstable sort gives the same
    // result (and is much faster on the long, repetitive columns of large grids).
    v.sort_unstable_by(f64::total_cmp);
    let tol = match (v.first(), v.last()) {
        (Some(a), Some(b)) => a.abs().max(b.abs()).max(b - a) * 1e-9,
        _ => 0.0,
    };
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if out.last().is_none_or(|l| x - l > tol) {
            out.push(x);
        }
    }
    out
}

/// Index of the group of `x` in `reps` (from [`distinct`]).
fn index_of(reps: &[f64], x: f64) -> usize {
    reps.partition_point(|r| *r <= x).saturating_sub(1)
}

/// Arranges XYZ rows (`x`, `y`, `z` paired by index) on their grid. Rows with missing X or Y
/// are left out, Z beyond its column's end counts as missing. Fails for fewer than 2 × 2 grid
/// points and for scattered data: more than twice as many grid cells as rows.
pub(super) fn detect_grid(x: &[f64], y: &[f64], z: &[f64]) -> Result<Grid, GridError> {
    let rows: Vec<(f64, f64, f64)> = x
        .iter()
        .zip(y)
        .enumerate()
        .filter(|(_, (x, y))| x.is_finite() && y.is_finite())
        .map(|(i, (x, y))| (*x, *y, z.get(i).copied().unwrap_or(f64::NAN)))
        .collect();
    let xs = distinct(rows.iter().map(|r| r.0));
    let ys = distinct(rows.iter().map(|r| r.1));
    let (nx, ny) = (xs.len(), ys.len());
    if nx < 2 || ny < 2 {
        return Err(GridError::TooFew);
    }
    if nx.saturating_mul(ny) > rows.len().saturating_mul(2) {
        return Err(GridError::Irregular);
    }
    let mut zg = vec![f64::NAN; nx * ny];
    for (x, y, z) in rows {
        zg[index_of(&ys, y) * nx + index_of(&xs, x)] = z;
    }
    Ok(Grid { xs, ys, z: zg })
}

impl Grid {
    /// Z at (`xs[i]`, `ys[j]`).
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.z[j * self.xs.len() + i]
    }

    /// Smallest and largest finite Z.
    pub fn z_range(&self) -> Option<(f64, f64)> {
        self.z
            .iter()
            .filter(|v| v.is_finite())
            .fold(None, |acc, &v| match acc {
                None => Some((v, v)),
                Some((lo, hi)) => Some((f64::min(lo, v), f64::max(hi, v))),
            })
    }

    /// Bilinear interpolation of Z at (`x`, `y`), clamped to the grid; NaN next to a missing
    /// cell.
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        let (i, u) = locate(&self.xs, x);
        let (j, v) = locate(&self.ys, y);
        let (a, b) = (self.at(i, j), self.at(i + 1, j));
        let (c, d) = (self.at(i, j + 1), self.at(i + 1, j + 1));
        (1.0 - v) * ((1.0 - u) * a + u * b) + v * ((1.0 - u) * c + u * d)
    }

    /// The four corners of cell (`i`, `j`) counter-clockwise from (xs[i], ys[j]), or `None`
    /// if one is missing.
    fn cell(&self, i: usize, j: usize) -> Option<Cell> {
        let (x0, x1, y0, y1) = (self.xs[i], self.xs[i + 1], self.ys[j], self.ys[j + 1]);
        let z = [
            self.at(i, j),
            self.at(i + 1, j),
            self.at(i + 1, j + 1),
            self.at(i, j + 1),
        ];
        z.iter().all(|v| v.is_finite()).then_some(Cell {
            p: [(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            z,
        })
    }
}

/// The interval of ascending `v` containing `x` (clamped) and the fraction within it.
pub(super) fn locate(v: &[f64], x: f64) -> (usize, f64) {
    let n = v.len();
    let x = x.clamp(v[0], v[n - 1]);
    let k = v.partition_point(|r| *r <= x).clamp(1, n - 1) - 1;
    (k, ((x - v[k]) / (v[k + 1] - v[k])).clamp(0.0, 1.0))
}

/// Cell edges around grid values `v` (at least two): midpoints between neighbours, half a
/// spacing beyond the outermost values.
pub(super) fn cell_edges(v: &[f64]) -> Vec<f64> {
    let n = v.len();
    let mut e = Vec::with_capacity(n + 1);
    e.push(v[0] - (v[1] - v[0]) / 2.0);
    e.extend(v.windows(2).map(|w| (w[0] + w[1]) / 2.0));
    e.push(v[n - 1] + (v[n - 1] - v[n - 2]) / 2.0);
    e
}

/// One grid cell: corners counter-clockwise (edge `k` runs from corner `k` to `k + 1`).
struct Cell {
    p: [XY; 4],
    z: [f64; 4],
}

fn lerp(a: XY, b: XY, t: f64) -> XY {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

impl Cell {
    /// Where `level` crosses edge `k`: the fraction along the edge (from corner `k`) and the
    /// point. Always computed from the lower grid corner, so both cells sharing an edge get
    /// the same bits.
    fn crossing(&self, k: usize, level: f64) -> Option<(f64, XY)> {
        let (a, b) = (k, (k + 1) % 4);
        if (self.z[a] > level) == (self.z[b] > level) {
            return None;
        }
        let forward = k < 2;
        let (ca, cb) = if forward { (a, b) } else { (b, a) };
        let t = (level - self.z[ca]) / (self.z[cb] - self.z[ca]);
        let pt = lerp(self.p[ca], self.p[cb], t);
        Some((if forward { t } else { 1.0 - t }, pt))
    }

    /// The pairs of edges joined by the contour of `level` (marching squares). A saddle
    /// (opposite corners on the same side) is resolved by the cell centre: the corners on its
    /// side are connected through the cell.
    fn chords(&self, level: f64) -> Vec<(usize, usize)> {
        let above = self.z.map(|v| v > level);
        let cross: Vec<usize> = (0..4).filter(|&k| above[k] != above[(k + 1) % 4]).collect();
        match cross.len() {
            2 => vec![(cross[0], cross[1])],
            4 => {
                let centre = self.z.iter().sum::<f64>() / 4.0;
                if (centre > level) == above[0] {
                    // Corners 0 and 2 connected: cut off corners 1 and 3.
                    vec![(0, 1), (2, 3)]
                } else {
                    vec![(3, 0), (1, 2)]
                }
            }
            _ => Vec::new(),
        }
    }

    /// The parts of the cell where `lo < z <= hi` (`lo` may be −∞, `hi` +∞), as polygons:
    /// the cell outline where it lies in the band, joined by the contour chords of `lo` and
    /// `hi`.
    fn band(&self, lo: f64, hi: f64) -> Vec<Vec<XY>> {
        // Outline points: corners and crossings in order; crossings carry (level, edge,
        // entering the band when walking on).
        type Crossing = (usize, usize, bool);
        let mut outline: Vec<(XY, Option<Crossing>)> = Vec::new();
        for k in 0..4 {
            outline.push((self.p[k], None));
            let zb = self.z[(k + 1) % 4];
            let mut cs: Vec<(f64, XY, Crossing)> = Vec::new();
            for (li, level) in [(0, lo), (1, hi)] {
                if !level.is_finite() {
                    continue;
                }
                if let Some((t, pt)) = self.crossing(k, level) {
                    let entering = if li == 0 { zb > lo } else { zb <= hi };
                    cs.push((t, pt, (li, k, entering)));
                }
            }
            cs.sort_by(|a, b| a.0.total_cmp(&b.0));
            outline.extend(cs.into_iter().map(|(_, pt, c)| (pt, Some(c))));
        }
        if outline.iter().all(|e| e.1.is_none()) {
            let z = self.z[0];
            return if z > lo && z <= hi {
                vec![self.p.to_vec()]
            } else {
                Vec::new()
            };
        }
        let chords = [
            if lo.is_finite() {
                self.chords(lo)
            } else {
                Vec::new()
            },
            if hi.is_finite() {
                self.chords(hi)
            } else {
                Vec::new()
            },
        ];
        let partner = |li: usize, edge: usize| -> Option<usize> {
            let other = chords[li].iter().find_map(|&(a, b)| {
                if a == edge {
                    Some(b)
                } else if b == edge {
                    Some(a)
                } else {
                    None
                }
            })?;
            outline
                .iter()
                .position(|e| e.1.is_some_and(|c| c.0 == li && c.1 == other))
        };
        let n = outline.len();
        let mut used = vec![false; n];
        let mut polys = Vec::new();
        for s in 0..n {
            if used[s] || !outline[s].1.is_some_and(|c| c.2) {
                continue;
            }
            let mut poly = Vec::new();
            let mut p = s;
            for _ in 0..n {
                used[p] = true;
                poly.push(outline[p].0);
                // Along the outline (corners in the band) to the next crossing, leaving it.
                let mut q = (p + 1) % n;
                while outline[q].1.is_none() {
                    poly.push(outline[q].0);
                    q = (q + 1) % n;
                }
                used[q] = true;
                poly.push(outline[q].0);
                let Some((li, edge, _)) = outline[q].1 else {
                    break;
                };
                // Across the cell along the chord.
                match partner(li, edge) {
                    Some(r) if r != s && !used[r] => p = r,
                    _ => break,
                }
            }
            polys.push(poly);
        }
        polys
    }
}

/// Global id of edge `k` of cell (`i`, `j`) on a grid `nx` wide: horizontal edges are even,
/// vertical ones odd.
fn edge_id(nx: usize, i: usize, j: usize, k: usize) -> usize {
    match k {
        0 => 2 * (j * nx + i),
        1 => 2 * (j * nx + i + 1) + 1,
        2 => 2 * ((j + 1) * nx + i),
        _ => 2 * (j * nx + i) + 1,
    }
}

/// Contour polylines of a rectangular grid with ascending axes and row-major Z values.
/// Missing Z values may be NaN. Closed lines repeat their first point.
pub fn grid_contour_lines(xs: &[f64], ys: &[f64], z: &[f64], level: f64) -> Vec<Vec<(f64, f64)>> {
    if xs.len() < 2 || ys.len() < 2 || xs.len().checked_mul(ys.len()) != Some(z.len()) {
        return Vec::new();
    }
    contour_lines(
        &Grid {
            xs: xs.to_vec(),
            ys: ys.to_vec(),
            z: z.to_vec(),
        },
        level,
    )
}

/// The contour lines of `level` as polylines in data coordinates; closed lines end with their
/// first point.
pub(super) fn contour_lines(g: &Grid, level: f64) -> Vec<Vec<XY>> {
    let nx = g.xs.len();
    let mut pts: HashMap<usize, XY> = HashMap::new();
    let mut segs: Vec<[usize; 2]> = Vec::new();
    for j in 0..g.ys.len() - 1 {
        for i in 0..nx - 1 {
            let Some(cell) = g.cell(i, j) else { continue };
            for (a, b) in cell.chords(level) {
                let ends = [a, b].map(|k| {
                    let id = edge_id(nx, i, j, k);
                    if let Some((_, p)) = cell.crossing(k, level) {
                        pts.insert(id, p);
                    }
                    id
                });
                segs.push(ends);
            }
        }
    }
    let mut adj: HashMap<usize, Vec<usize>> = HashMap::new();
    for (s, ends) in segs.iter().enumerate() {
        for e in ends {
            adj.entry(*e).or_default().push(s);
        }
    }
    let mut used = vec![false; segs.len()];
    let mut lines = Vec::new();
    let mut walk = |seg: usize, edge: usize, used: &mut Vec<bool>| {
        let mut chain = vec![pts[&edge]];
        let (mut seg, mut edge) = (seg, edge);
        loop {
            used[seg] = true;
            let other = if segs[seg][0] == edge {
                segs[seg][1]
            } else {
                segs[seg][0]
            };
            chain.push(pts[&other]);
            match adj[&other].iter().find(|s| !used[**s]) {
                Some(&next) => (seg, edge) = (next, other),
                None => break,
            }
        }
        lines.push(chain);
    };
    // Open lines (ending at the grid border or a missing cell) first, then closed loops.
    for s in 0..segs.len() {
        for e in segs[s] {
            if !used[s] && adj[&e].len() == 1 {
                walk(s, e, &mut used);
            }
        }
    }
    for s in 0..segs.len() {
        if !used[s] {
            walk(s, segs[s][0], &mut used);
        }
    }
    lines
}

/// The filled bands as polygons in data coordinates: entry `k` holds the band between the
/// bounds `k` and `k + 1` of `−∞, levels…, +∞` (`levels` ascending). Cells inside one band are
/// merged along rows.
pub(super) fn band_polygons(g: &Grid, levels: &[f64]) -> Vec<Vec<Vec<XY>>> {
    let mut bands: Vec<Vec<Vec<XY>>> = vec![Vec::new(); levels.len() + 1];
    let bound = |k: usize| -> (f64, f64) {
        (
            if k == 0 {
                f64::NEG_INFINITY
            } else {
                levels[k - 1]
            },
            levels.get(k).copied().unwrap_or(f64::INFINITY),
        )
    };
    // Band of a value: the number of levels below it (`lo < z <= hi`).
    let band_of = |v: f64| levels.partition_point(|l| *l < v);
    let (nx, ny) = (g.xs.len(), g.ys.len());
    for j in 0..ny - 1 {
        // A run of whole cells in one band: (band, first cell, last cell).
        let mut run: Option<(usize, usize, usize)> = None;
        let flush = |run: &mut Option<(usize, usize, usize)>, bands: &mut Vec<Vec<Vec<XY>>>| {
            if let Some((k, i0, i1)) = run.take() {
                let (x0, x1, y0, y1) = (g.xs[i0], g.xs[i1 + 1], g.ys[j], g.ys[j + 1]);
                bands[k].push(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
            }
        };
        for i in 0..nx - 1 {
            let Some(cell) = g.cell(i, j) else {
                flush(&mut run, &mut bands);
                continue;
            };
            let ks = cell.z.map(band_of);
            let (k0, k1) = (
                *ks.iter().min().unwrap_or(&0),
                *ks.iter().max().unwrap_or(&0),
            );
            if k0 == k1 {
                match &mut run {
                    Some((k, _, last)) if *k == k0 && *last + 1 == i => *last = i,
                    _ => {
                        flush(&mut run, &mut bands);
                        run = Some((k0, i, i));
                    }
                }
                continue;
            }
            flush(&mut run, &mut bands);
            for (k, band) in bands.iter_mut().enumerate().take(k1 + 1).skip(k0) {
                let (lo, hi) = bound(k);
                band.extend(cell.band(lo, hi));
            }
        }
        flush(&mut run, &mut bands);
    }
    bands
}

/// Heatmap or contour data of a plot: the grid (or why there is none), Z and colour ranges,
/// and the contour levels.
pub(super) struct FieldData {
    pub grid: Result<Grid, GridError>,
    /// Range the colour map spans.
    pub color_range: Option<(f64, f64)>,
    /// Contour levels, ascending.
    pub levels: Vec<f64>,
    /// Image plots: RGB channels or the image file.
    pub image: Option<super::image::ImageExtra>,
}

impl FieldData {
    /// The field of `plot` from its X and Y values and Z column values `z`.
    pub fn new(plot: &Plot, x: &[f64], y: &[f64], z: Option<&[f64]>) -> Self {
        let grid = match z.filter(|z| !z.is_empty()) {
            Some(z) => detect_grid(x, y, z),
            None => Err(GridError::NoZ),
        };
        let z_range = grid.as_ref().ok().and_then(Grid::z_range);
        let color_range = grid
            .as_ref()
            .ok()
            .and_then(|g| plot.modifiers.color_range(&g.z));
        let levels = match (plot.kind, z_range) {
            (PlotKind::Contour | PlotKind::PolarMap, Some(r)) => plot.contour.level_values(r),
            _ => Vec::new(),
        };
        Self {
            grid,
            color_range,
            levels,
            image: None,
        }
    }

    /// Why the plot cannot be drawn, if it cannot.
    pub fn warning(&self, kind: PlotKind) -> Option<String> {
        if let Some(w) = self.image.as_ref().and_then(|i| i.warning()) {
            return w;
        }
        self.grid.as_ref().err().map(|e| e.message(kind))
    }

    /// Corners of the area the plot covers in data coordinates (cell edges of a heatmap or
    /// image, the outermost grid points of a contour plot, the rectangle of an image file).
    pub fn extent_points(&self, kind: PlotKind) -> Vec<XY> {
        if let Some(r) = self.image.as_ref().and_then(|i| i.file_rect()) {
            return vec![(r.0, r.1), (r.2, r.3)];
        }
        let Ok(g) = &self.grid else {
            return Vec::new();
        };
        let (xs, ys) = if matches!(kind, PlotKind::Heatmap | PlotKind::Image) {
            (cell_edges(&g.xs), cell_edges(&g.ys))
        } else {
            (g.xs.clone(), g.ys.clone())
        };
        vec![(xs[0], ys[0]), (xs[xs.len() - 1], ys[ys.len() - 1])]
    }
}

/// Fill paths grouped by colour, in order of first use.
#[derive(Default)]
pub(super) struct ColorGroups {
    index: HashMap<[u8; 4], usize>,
    paths: Vec<(Color, BezPath)>,
}

impl ColorGroups {
    /// The path of the shapes in colour `c` (new and empty on first use).
    pub(super) fn path(&mut self, c: Color) -> &mut BezPath {
        let paths = &mut self.paths;
        let k = *self.index.entry([c.r, c.g, c.b, c.a]).or_insert_with(|| {
            paths.push((c, BezPath::new()));
            paths.len() - 1
        });
        &mut self.paths[k].1
    }

    /// Fills the paths; with `seal`, also strokes their outlines that wide in the same colour,
    /// so no background shows through the anti-aliased seams between neighbouring shapes.
    pub(super) fn draw(self, out: &mut Vec<Primitive>, id: ObjectId, seal: Option<f64>) {
        for (c, path) in self.paths {
            if let Some(w) = seal {
                let line = crate::style::LineStyle::solid(c, w);
                push_line(out, path.clone(), &line, Cap::Butt, id);
            }
            push_fill(out, path, c, id);
        }
    }
}

/// Polygon through page points `pts` (nothing if one is invalid).
fn push_polygon(path: &mut BezPath, pts: impl IntoIterator<Item = Point>) {
    let pts: Vec<Point> = pts.into_iter().collect();
    if pts.len() < 3 || pts.iter().any(|p| !p.is_finite()) {
        return;
    }
    let mut poly = polyline(&pts);
    poly.close_path();
    path.extend(poly.elements().iter().copied());
}

/// Draws a heatmap or contour plot. `label_id` is the id of the level labels.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    plot: &Plot,
    f: &FieldData,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
    label_id: ObjectId,
    view: Option<Rect>,
) {
    if plot.kind == PlotKind::Image {
        super::image::draw(out, plot, f, x, y, id);
        return;
    }
    // Polar maps are drawn by polar layers only (`polar_map.rs`).
    if plot.kind == PlotKind::PolarMap {
        return;
    }
    let (Ok(g), Some(range)) = (&f.grid, f.color_range) else {
        return;
    };
    if plot.kind == PlotKind::Heatmap {
        draw_heatmap(out, plot, g, range, x, y, id);
    } else {
        draw_contour(out, plot, f, g, range, (x, y), (id, label_id), view);
    }
}

/// How far heatmap cells reach beyond their edges, in points.
const CELL_OVERLAP: f64 = 0.15;

fn draw_heatmap(
    out: &mut Vec<Primitive>,
    plot: &Plot,
    g: &Grid,
    range: (f64, f64),
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let m = &plot.modifiers;
    let (ex, ey) = (cell_edges(&g.xs), cell_edges(&g.ys));
    let (xm, ym) = (x.mapper(), y.mapper());
    let px: Vec<f64> = ex.iter().map(|v| xm.to_pt(*v)).collect();
    let py: Vec<f64> = ey.iter().map(|v| ym.to_pt(*v)).collect();
    let smooth = plot.contour.smoothing == HeatmapSmoothing::Bilinear;
    let nx = g.xs.len();
    let mut groups = ColorGroups::default();
    // Cells overlap their neighbours a little, so no background shows through the
    // anti-aliased seams between them (the colour map colours are opaque).
    let rect = |groups: &mut ColorGroups, c: Color, x0: f64, x1: f64, y0: f64, y1: f64| {
        let r = Rect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
            .inflate(CELL_OVERLAP, CELL_OVERLAP);
        if r.is_finite() {
            groups.path(c).extend(r.path_elements(0.1));
        }
    };
    for j in 0..g.ys.len() {
        // Neighbouring cells of one colour are drawn as one rectangle.
        let mut run: Option<(Color, usize, usize)> = None;
        for i in 0..nx {
            let v = g.at(i, j);
            let c = m.color_of(v, range);
            if smooth && c.is_some() {
                let s = ((px[i + 1] - px[i]).abs().max((py[j + 1] - py[j]).abs()) / 3.0)
                    .ceil()
                    .clamp(1.0, 8.0) as usize;
                for b in 0..s {
                    for a in 0..s {
                        let (u0, u1) = (a as f64 / s as f64, (a + 1) as f64 / s as f64);
                        let (v0, v1) = (b as f64 / s as f64, (b + 1) as f64 / s as f64);
                        let um = (u0 + u1) / 2.0;
                        let vm = (v0 + v1) / 2.0;
                        let xd = ex[i] + (ex[i + 1] - ex[i]) * um;
                        let yd = ey[j] + (ey[j + 1] - ey[j]) * vm;
                        let z = Some(g.sample(xd, yd))
                            .filter(|z| z.is_finite())
                            .unwrap_or(v);
                        let Some(c) = m.color_of(z, range) else {
                            continue;
                        };
                        let lx = |u: f64| px[i] + (px[i + 1] - px[i]) * u;
                        let ly = |u: f64| py[j] + (py[j + 1] - py[j]) * u;
                        rect(&mut groups, c, lx(u0), lx(u1), ly(v0), ly(v1));
                    }
                }
                continue;
            }
            match (c, &mut run) {
                (Some(c), Some((rc, _, last))) if *rc == c => *last = i,
                (c, run) => {
                    if let Some((rc, i0, i1)) = run.take() {
                        rect(&mut groups, rc, px[i0], px[i1 + 1], py[j], py[j + 1]);
                    }
                    *run = c.map(|c| (c, i, i));
                }
            }
        }
        if let Some((rc, i0, i1)) = run {
            rect(&mut groups, rc, px[i0], px[i1 + 1], py[j], py[j + 1]);
        }
    }
    groups.draw(out, id, None);
}

#[allow(clippy::too_many_arguments)]
fn draw_contour(
    out: &mut Vec<Primitive>,
    plot: &Plot,
    f: &FieldData,
    g: &Grid,
    range: (f64, f64),
    (x, y): (&AxisMap, &AxisMap),
    (id, label_id): (ObjectId, ObjectId),
    view: Option<Rect>,
) {
    let m = &plot.modifiers;
    let cs = &plot.contour;
    let (xm, ym) = (x.mapper(), y.mapper());
    let page = |p: &XY| Point::new(xm.to_pt(p.0), ym.to_pt(p.1));
    let levels = &f.levels;
    if cs.fill {
        let Some((zlo, zhi)) = g.z_range() else {
            return;
        };
        let mut groups = ColorGroups::default();
        for (k, polys) in band_polygons(g, levels).iter().enumerate() {
            // The band's colour is that of its middle value.
            let lo = if k == 0 { zlo } else { levels[k - 1] };
            let hi = levels.get(k).copied().unwrap_or(zhi);
            // A density is left blank below its lowest level (as seaborn's kdeplot).
            if k == 0 && plot.kind == PlotKind::Kde2D {
                continue;
            }
            let Some(c) = m.color_of((lo + hi) / 2.0, range) else {
                continue;
            };
            let path = groups.path(c);
            for poly in polys {
                push_polygon(path, poly.iter().map(page));
            }
        }
        groups.draw(out, id, Some(0.5));
    }
    if !(cs.lines || cs.labels) {
        return;
    }
    let font = &cs.label_font;
    let style = text_style(font);
    let mut labels: Vec<(Point, f64, String)> = Vec::new();
    for &level in levels {
        let text = format_sig(level, cs.label_digits);
        let size = measure(&text, &style);
        let mut path = BezPath::new();
        for line in contour_lines(g, level) {
            let pts: Vec<Point> = line.iter().map(page).collect();
            if pts.iter().any(|p| !p.is_finite()) {
                continue;
            }
            let pieces = if cs.labels && !text.is_empty() {
                let (pieces, placed) = place_labels(&pts, size.width, size.height, view);
                labels.extend(placed.into_iter().map(|(p, a)| (p, a, text.clone())));
                pieces
            } else {
                vec![pts]
            };
            for piece in pieces.iter().filter(|p| p.len() >= 2) {
                path.extend(polyline(piece).elements().iter().copied());
            }
        }
        if cs.lines {
            let mut line = cs.line.clone();
            if cs.line_color == ContourLineColor::ByLevel
                && let Some(c) = m.color_of(level, range)
            {
                line.color = c;
            }
            push_line(out, path, &line, Cap::Butt, id);
        }
    }
    for (p, angle, text) in labels {
        draw_text(out, p, Anchor::Center, &text, font, angle, label_id);
    }
}

/// Spacing between labels along one contour line in points.
const LABEL_SPACING: f64 = 250.0;

/// Places level labels of `width` × `height` on the polyline `line` (page points): on fairly
/// straight stretches, one per [`LABEL_SPACING`] of length, inside `view`. Returns the pieces
/// of the line left after cutting out the labels, and each label's centre and angle (degrees
/// counter-clockwise, reading direction left to right).
pub(super) fn place_labels(
    line: &[Point],
    width: f64,
    height: f64,
    view: Option<Rect>,
) -> (Vec<Vec<Point>>, Vec<(Point, f64)>) {
    let n = line.len();
    let mut cum = Vec::with_capacity(n);
    let mut total = 0.0;
    for (k, p) in line.iter().enumerate() {
        if k > 0 {
            total += p.distance(line[k - 1]);
        }
        cum.push(total);
    }
    // The stretch cut out for a label: its width and a little room on either side.
    let gap = width + height * 0.8;
    if n < 2 || total < 3.0 * gap {
        return (vec![line.to_vec()], Vec::new());
    }
    let at = |s: f64| -> Point {
        let k = cum.partition_point(|c| *c < s).clamp(1, n - 1);
        let seg = cum[k] - cum[k - 1];
        let t = if seg > 0.0 {
            ((s - cum[k - 1]) / seg).clamp(0.0, 1.0)
        } else {
            0.0
        };
        line[k - 1].lerp(line[k], t)
    };
    let count = (total / LABEL_SPACING).floor().clamp(1.0, 20.0) as usize;
    let part = total / count as f64;
    let inside = view.map(|v| v.inset(-gap / 2.0));
    let mut cuts: Vec<(f64, f64)> = Vec::new();
    let mut placed = Vec::new();
    for m in 0..count {
        let target = (m as f64 + 0.5) * part;
        let (from, to) = (
            m as f64 * part + gap / 2.0,
            (m + 1) as f64 * part - gap / 2.0,
        );
        let mut best: Option<(f64, f64)> = None;
        let mut s = from;
        while s <= to {
            let (a, b) = (at(s - gap / 2.0), at(s + gap / 2.0));
            let straight = a.distance(b) / gap;
            let ok = straight > 0.95 && inside.is_none_or(|v| v.contains(at(s)));
            let score = straight - 0.2 * (s - target).abs() / part;
            if ok && best.is_none_or(|(_, sc)| score > sc) {
                best = Some((s, score));
            }
            s += 2.0;
        }
        let Some((s, _)) = best else { continue };
        let (a, b) = (at(s - gap / 2.0), at(s + gap / 2.0));
        let mut angle = -(b.y - a.y).atan2(b.x - a.x).to_degrees();
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle <= -90.0 {
            angle += 180.0;
        }
        cuts.push((s - gap / 2.0, s + gap / 2.0));
        placed.push((at(s), angle));
    }
    // The line without the cut stretches.
    let mut pieces = Vec::new();
    let mut start = 0.0;
    for (a, b) in cuts.into_iter().chain(std::iter::once((total, total))) {
        if a > start {
            let mut piece = vec![at(start)];
            piece.extend(
                (0..n)
                    .filter(|&k| cum[k] > start && cum[k] < a)
                    .map(|k| line[k]),
            );
            piece.push(at(a));
            pieces.push(piece);
        }
        start = b;
    }
    (pieces, placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polygon_area(p: &[XY]) -> f64 {
        let n = p.len();
        (0..n)
            .map(|k| {
                let (a, b) = (p[k], p[(k + 1) % n]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            / 2.0
    }

    /// A grid of `f` at `xs` × `ys`, rows in the given order.
    fn grid_of(xs: &[f64], ys: &[f64], f: impl Fn(f64, f64) -> f64) -> Grid {
        let mut z = Vec::new();
        for &y in ys {
            for &x in xs {
                z.push(f(x, y));
            }
        }
        Grid {
            xs: xs.to_vec(),
            ys: ys.to_vec(),
            z,
        }
    }

    fn range(a: f64, b: f64, n: usize) -> Vec<f64> {
        (0..n)
            .map(|k| a + (b - a) * k as f64 / (n - 1) as f64)
            .collect()
    }

    #[test]
    fn grid_detection_shuffled_rows_and_missing_cells() {
        // A 3 × 2 grid (x = 0.1, 0.2, 0.3 as computed values; y = 10, 20), z = 10x + y, rows
        // shuffled, one cell missing.
        let mut rows: Vec<(f64, f64)> = Vec::new();
        for y in [10.0, 20.0] {
            for i in 1..=3 {
                rows.push((f64::from(i) * 0.1, y));
            }
        }
        let order = [4, 0, 5, 2, 1];
        let x: Vec<f64> = order.iter().map(|&k| rows[k].0).collect();
        let y: Vec<f64> = order.iter().map(|&k| rows[k].1).collect();
        let z: Vec<f64> = order
            .iter()
            .map(|&k| 10.0 * rows[k].0 + rows[k].1)
            .collect();
        let g = detect_grid(&x, &y, &z).unwrap();
        assert_eq!(g.xs.len(), 3);
        assert_eq!(g.ys, vec![10.0, 20.0]);
        // Row 3 (x = 0.1·1, y = 20) is missing.
        assert!(g.at(0, 1).is_nan());
        for (i, j) in [(0, 0), (1, 0), (2, 0), (1, 1), (2, 1)] {
            let expected = 10.0 * g.xs[i] + g.ys[j];
            assert!((g.at(i, j) - expected).abs() < 1e-12, "({i}, {j})");
        }
        // 0.1 + 0.2 ≠ 0.3 in binary: values a few ulps apart are one grid column.
        let x = [0.1 + 0.2, 0.3, 0.1, 0.1];
        let y = [1.0, 2.0, 1.0, 2.0];
        let g = detect_grid(&x, &y, &[1.0, 2.0, 3.0, 4.0]).unwrap();
        assert_eq!(g.xs.len(), 2);
        // Rows without X or Y are left out; Z beyond its end is missing.
        let g = detect_grid(
            &[0.0, 1.0, 0.0, 1.0, f64::NAN],
            &[0.0, 0.0, 1.0, 1.0, 5.0],
            &[1.0, 2.0, 3.0],
        )
        .unwrap();
        assert_eq!(g.ys, vec![0.0, 1.0]);
        assert!(g.at(1, 1).is_nan());
    }

    #[test]
    fn scattered_data_is_not_a_grid() {
        let x: Vec<f64> = (0..50).map(|i| f64::from(i * 37 % 50) * 0.13).collect();
        let y: Vec<f64> = (0..50).map(|i| f64::from(i * 11 % 50) * 0.7).collect();
        let z = vec![1.0; 50];
        assert_eq!(detect_grid(&x, &y, &z), Err(GridError::Irregular));
        assert_eq!(
            detect_grid(&[1.0, 1.0], &[1.0, 2.0], &[1.0, 2.0]),
            Err(GridError::TooFew)
        );
    }

    /// z = x² + y²: the contour of level r² is a circle of radius r; marching squares puts
    /// every vertex on a grid edge, where linear interpolation of the quadratic is off by at
    /// most a fraction of the grid spacing.
    #[test]
    fn contours_of_paraboloid_are_circles() {
        let v = range(-2.0, 2.0, 81);
        let g = grid_of(&v, &v, |x, y| x * x + y * y);
        for level in [0.5, 1.0, 2.0] {
            let lines = contour_lines(&g, level);
            assert_eq!(lines.len(), 1, "one closed line at {level}");
            let line = &lines[0];
            assert_eq!(line.first(), line.last(), "closed");
            assert!(line.len() > 40);
            let r = f64::sqrt(level);
            for p in line {
                let d = p.0.hypot(p.1);
                assert!((d - r).abs() / r < 0.01, "level {level}: |{p:?}| = {d}");
            }
            // The enclosed area is close to π r².
            let area = polygon_area(line).abs();
            let circle = std::f64::consts::PI * level;
            assert!((area - circle).abs() / circle < 0.01, "{area} vs {circle}");
        }
    }

    /// A saddle cell: corners 0 and 2 high, 1 and 3 low. The centre (mean) decides which pair
    /// is connected, and the lines and bands agree with each other.
    #[test]
    fn saddle_resolved_by_centre() {
        let xs = [0.0, 1.0];
        // Corner order (0,0), (1,0), (1,1), (0,1): 1, 0, 1, 0 (+ shift).
        let mk = |shift: f64| Grid {
            xs: xs.to_vec(),
            ys: xs.to_vec(),
            z: vec![1.0 + shift, 0.0, 0.0, 1.0 + shift],
        };
        // Grid z index j*2+i: (0,0)=1, (1,0)=0, (0,1)=0, (1,1)=1.
        let high = mk(0.4); // centre 0.7 > 0.5: high corners connected
        let low = mk(-0.4); // centre 0.3 < 0.5: high corners isolated
        let cell = high.cell(0, 0).unwrap();
        assert_eq!(cell.chords(0.5), vec![(0, 1), (2, 3)]);
        let cell = low.cell(0, 0).unwrap();
        assert_eq!(cell.chords(0.5), vec![(3, 0), (1, 2)]);
        for g in [&high, &low] {
            let lines = contour_lines(g, 0.5);
            assert_eq!(lines.len(), 2);
            let bands = band_polygons(g, &[0.5]);
            let (below, above) = (&bands[0], &bands[1]);
            if std::ptr::eq(g, &high) {
                // High corners connected: one band region above, two corner triangles below.
                assert_eq!((above.len(), below.len()), (1, 2));
            } else {
                assert_eq!((above.len(), below.len()), (2, 1));
            }
            let total: f64 = bands.iter().flatten().map(|p| polygon_area(p)).sum();
            assert!((total - 1.0).abs() < 1e-12, "{total}");
            // Every line vertex is a vertex of a band polygon on either side.
            for p in lines.iter().flatten() {
                assert!(above.iter().flatten().any(|q| q == p));
                assert!(below.iter().flatten().any(|q| q == p));
            }
        }
    }

    /// The filled bands cover the grid area exactly (no gaps, no overlaps), for a smooth field
    /// with many levels and for a field with a missing cell.
    #[test]
    fn bands_cover_the_grid() {
        let xs = range(-1.0, 2.0, 31);
        let ys = range(0.0, 1.5, 17);
        let f = |x: f64, y: f64| (3.0 * x).sin() * (2.0 * y).cos() + 0.3 * x * y;
        let g = grid_of(&xs, &ys, f);
        let levels: Vec<f64> = range(-1.2, 1.2, 13);
        let bands = band_polygons(&g, &levels);
        assert_eq!(bands.len(), 14);
        let total: f64 = bands.iter().flatten().map(|p| polygon_area(p)).sum();
        let grid_area = 3.0 * 1.5;
        assert!((total - grid_area).abs() < 1e-9, "{total} vs {grid_area}");
        // No polygon is negative (all counter-clockwise).
        assert!(bands.iter().flatten().all(|p| polygon_area(p) >= -1e-15));
        // A missing grid point leaves its four cells blank.
        let mut holed = g.clone();
        holed.z[5 * 31 + 7] = f64::NAN;
        let total: f64 = band_polygons(&holed, &levels)
            .iter()
            .flatten()
            .map(|p| polygon_area(p))
            .sum();
        let cell = 0.1 * (1.5 / 16.0);
        assert!((total - (grid_area - 4.0 * cell)).abs() < 1e-9, "{total}");
    }

    #[test]
    fn bilinear_sample() {
        let g = grid_of(&[0.0, 2.0], &[0.0, 1.0], |x, y| x + 10.0 * y);
        assert!((g.sample(1.0, 0.5) - 6.0).abs() < 1e-12);
        // Clamped outside the grid.
        assert!((g.sample(5.0, -1.0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn labels_break_the_line() {
        let line: Vec<Point> = (0..=100)
            .map(|i| Point::new(f64::from(i) * 4.0, 50.0))
            .collect();
        let (pieces, placed) = place_labels(&line, 20.0, 8.0, None);
        assert_eq!(placed.len(), 1);
        let (c, angle) = placed[0];
        assert!(
            (c.x - 200.0).abs() < 2.5 && angle.abs() < 1e-9,
            "{c:?} {angle}"
        );
        assert_eq!(pieces.len(), 2);
        let gap = pieces[1][0].x - pieces[0].last().unwrap().x;
        assert!((gap - (20.0 + 8.0 * 0.8)).abs() < 1e-9, "{gap}");
        // Too short for a label: unchanged.
        let (pieces, placed) = place_labels(&line[..10], 20.0, 8.0, None);
        assert!(placed.is_empty() && pieces[0].len() == 10);
        // A line going up to the right reads upwards (positive angle, counter-clockwise).
        let up: Vec<Point> = (0..=100)
            .map(|i| Point::new(f64::from(i) * 3.0, 400.0 - f64::from(i) * 3.0))
            .collect();
        let (_, placed) = place_labels(&up, 20.0, 8.0, None);
        assert!((placed[0].1 - 45.0).abs() < 1e-6, "{}", placed[0].1);
    }
}
