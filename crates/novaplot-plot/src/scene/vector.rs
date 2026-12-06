//! Vector field and streamline plots.
//!
//! Arrows: each row's vector is turned into a page vector (an angle on the page and a
//! magnitude, or the page offset of the data components), and all are scaled by one factor so
//! that the longest is one grid spacing (the smallest distance between neighbouring grid
//! lines of the positions, or the mean point distance of scattered positions) times the
//! length scale.
//!
//! Streamlines follow Jobard & Lefer, "Creating evenly-spaced streamlines of arbitrary
//! density" (1997): lines are integrated (classic fourth-order Runge–Kutta on the normalised
//! direction field, in page space) from a seed forwards and backwards until they leave the
//! grid, reach a point where the field vanishes, or come closer than half the separation to
//! another line. New seeds are taken one separation to either side of the lines drawn so far,
//! then from a regular grid, and are used only where no line passes within the separation.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_core::Color;
use novaplot_render::kurbo::{BezPath, Cap, Point, Vec2};
use novaplot_render::{ObjectId, Primitive};

use super::axes::{AxisMap, PlotData};
use super::contour::{Grid, GridError, detect_grid};
use super::{push_fill, push_line};
use crate::graph::{Plot, PlotKind};
use crate::style::LineStyle;
use crate::vector::{VectorAnchor, VectorMode};

/// A point in data coordinates.
type XY = (f64, f64);

/// The vectors of a vector field or streamline plot.
pub(super) struct VectorData {
    /// U column values (angle or X component), paired with X and Y by row.
    pub u: Arc<[f64]>,
    /// V column values (magnitude or Y component).
    pub v: Arc<[f64]>,
    /// Magnitude of every row (NaN where missing).
    pub magnitude: Vec<f64>,
    /// Range of the colour map over the magnitudes, if coloured by magnitude.
    pub color_range: Option<(f64, f64)>,
    /// Streamlines: the U and V grids, or why the data is not on a grid.
    pub grid: Option<Result<(Grid, Grid), GridError>>,
}

impl VectorData {
    /// The vectors of `plot` at its X and Y values (`len` rows) from the U and V column values.
    pub fn new(plot: &Plot, x: &[f64], y: &[f64], u: Arc<[f64]>, v: Arc<[f64]>) -> Self {
        let n = x.len().min(y.len());
        let at = |c: &[f64], i: usize| c.get(i).copied().unwrap_or(f64::NAN);
        let magnitude: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b) = (at(&u, i), at(&v, i));
                let m = match plot.vector.mode {
                    VectorMode::AngleMagnitude => b.abs(),
                    VectorMode::Components => a.hypot(b),
                };
                if a.is_finite() && b.is_finite() {
                    m
                } else {
                    f64::NAN
                }
            })
            .collect();
        let color_range = plot
            .colored_by_magnitude()
            .then(|| plot.modifiers.color_range(&magnitude))
            .flatten();
        let grid = (plot.kind == PlotKind::Streamline).then(|| {
            if u.is_empty() || v.is_empty() {
                return Err(GridError::NoZ);
            }
            let gu = detect_grid(&x[..n], &y[..n], &u)?;
            let gv = detect_grid(&x[..n], &y[..n], &v)?;
            Ok((gu, gv))
        });
        Self {
            u,
            v,
            magnitude,
            color_range,
            grid,
        }
    }

    /// Why the plot cannot be drawn, if it cannot.
    pub fn warning(&self, kind: PlotKind) -> Option<String> {
        if self.u.is_empty() || self.v.is_empty() {
            let what = if kind == PlotKind::Streamline {
                "Streamlines"
            } else {
                "Vector field"
            };
            return Some(format!("{what}: no U or V column"));
        }
        match &self.grid {
            Some(Err(e)) => Some(e.message(kind)),
            _ => None,
        }
    }
}

/// The arrows of a vector plot as (source index, tail, tip, magnitude) in page points.
pub(super) fn arrows(
    d: &PlotData,
    vd: &VectorData,
    x: &AxisMap,
    y: &AxisMap,
) -> Vec<(usize, Point, Point, f64)> {
    let s = &d.plot.vector;
    let (xm, ym) = (x.mapper(), y.mapper());
    let n = d.len.min(vd.u.len()).min(vd.v.len());
    let mut raw = Vec::with_capacity(n);
    for i in 0..n {
        let (xi, yi, u, v) = (d.x[i], d.y[i], vd.u[i], vd.v[i]);
        let p = Point::new(xm.to_pt(xi), ym.to_pt(yi));
        let vec = match s.mode {
            // Counter-clockwise on the page, whose Y axis points down.
            VectorMode::AngleMagnitude => {
                let a = u.to_radians();
                Vec2::new(v * a.cos(), -v * a.sin())
            }
            VectorMode::Components => Point::new(xm.to_pt(xi + u), ym.to_pt(yi + v)) - p,
        };
        if p.is_finite() && vec.is_finite() {
            raw.push((p, vec, vd.magnitude.get(i).copied().unwrap_or(f64::NAN), i));
        }
    }
    let longest = raw.iter().map(|r| r.1.hypot()).fold(0.0, f64::max);
    // `f64::max` skips NaN, so `longest` is a number ≥ 0.
    if longest <= 0.0 {
        return Vec::new();
    }
    let pts: Vec<Point> = raw.iter().map(|r| r.0).collect();
    let k = grid_spacing(&pts) * s.length_scale / 100.0 / longest;
    raw.into_iter()
        .map(|(p, vec, m, i)| {
            let a = vec * k;
            let (tail, tip) = match s.anchor {
                VectorAnchor::Tail => (p, p + a),
                VectorAnchor::Center => (p - a * 0.5, p + a * 0.5),
                VectorAnchor::Head => (p - a, p),
            };
            (i, tail, tip, m)
        })
        .collect()
}

/// The grid spacing of positions `pts` (page points): the smallest distance between
/// neighbouring grid lines if they form a grid, else the mean distance between points over
/// their bounding box; 20 points for a single point.
pub(super) fn grid_spacing(pts: &[Point]) -> f64 {
    let xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.y).collect();
    if let Ok(g) = detect_grid(&xs, &ys, &[]) {
        let step = |v: &[f64]| {
            v.windows(2)
                .map(|w| w[1] - w[0])
                .filter(|d| *d > 1e-9)
                .fold(f64::INFINITY, f64::min)
        };
        let s = step(&g.xs).min(step(&g.ys));
        if s.is_finite() {
            return s;
        }
    }
    let n = pts.len();
    let bbox = pts
        .iter()
        .fold(None, |acc: Option<novaplot_render::kurbo::Rect>, p| {
            Some(acc.map_or_else(
                || novaplot_render::kurbo::Rect::from_points(*p, *p),
                |r| r.union_pt(*p),
            ))
        });
    match bbox {
        Some(r) if n > 1 && r.area() > 0.0 => (r.area() / n as f64).sqrt(),
        Some(r) if n > 1 && r.width().max(r.height()) > 0.0 => {
            r.width().max(r.height()) / (n - 1) as f64
        }
        _ => 20.0,
    }
}

/// Paths of one colour: shafts or lines (stroked), heads (filled).
#[derive(Default)]
struct Groups {
    index: HashMap<[u8; 4], usize>,
    paths: Vec<(Color, BezPath, BezPath)>,
}

impl Groups {
    fn get(&mut self, c: Color) -> &mut (Color, BezPath, BezPath) {
        let paths = &mut self.paths;
        let k = *self.index.entry([c.r, c.g, c.b, c.a]).or_insert_with(|| {
            paths.push((c, BezPath::new(), BezPath::new()));
            paths.len() - 1
        });
        &mut self.paths[k]
    }

    fn draw(self, out: &mut Vec<Primitive>, width: f64, id: ObjectId) {
        for (c, lines, heads) in self.paths {
            push_line(out, lines, &LineStyle::solid(c, width), Cap::Butt, id);
            push_fill(out, heads, c, id);
        }
    }
}

/// Adds a filled arrow head of length `size` with its tip at `tip`, pointing along `dir`
/// (unit vector); returns where the shaft should end (inside the head).
pub(super) fn push_head(path: &mut BezPath, tip: Point, dir: Vec2, size: f64) -> Point {
    if size <= 0.0 {
        return tip;
    }
    let base = tip - dir * size;
    let normal = Vec2::new(-dir.y, dir.x) * (size * 0.35);
    path.move_to(tip);
    path.line_to(base + normal);
    path.line_to(base - normal);
    path.close_path();
    tip - dir * (size * 0.7)
}

/// The colour of magnitude `m`: from the colour map if coloured by magnitude, else the
/// arrow colour.
fn color_of(plot: &Plot, range: Option<(f64, f64)>, m: f64) -> Color {
    range
        .and_then(|r| plot.modifiers.color_of(m, r))
        .unwrap_or(plot.vector.color)
}

/// Draws a vector field or streamline plot.
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    vd: &VectorData,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
    rows: Option<(&[usize], bool)>,
) {
    let plot = d.plot;
    let s = &plot.vector;
    let mut groups = Groups::default();
    if plot.kind == PlotKind::Streamline {
        draw_streamlines(&mut groups, plot, vd, x, y);
    } else {
        for (i, tail, tip, m) in arrows(d, vd, x, y) {
            if rows.is_some_and(|(rows, front)| rows.binary_search(&i).is_ok() != front) {
                continue;
            }
            let len = (tip - tail).hypot();
            if len.is_nan() || len <= 1e-9 {
                continue;
            }
            let dir = (tip - tail) / len;
            let g = groups.get(color_of(plot, vd.color_range, m));
            let end = push_head(&mut g.2, tip, dir, s.head_size.min(len * 0.4));
            g.1.move_to(tail);
            g.1.line_to(end);
        }
    }
    groups.draw(out, s.line_width, id);
}

fn draw_streamlines(groups: &mut Groups, plot: &Plot, vd: &VectorData, x: &AxisMap, y: &AxisMap) {
    let Some(Ok((gu, gv))) = &vd.grid else {
        return;
    };
    let s = &plot.vector;
    let (xm, ym) = (x.mapper(), y.mapper());
    let (x0, x1) = (gu.xs[0], gu.xs[gu.xs.len() - 1]);
    let (y0, y1) = (gu.ys[0], gu.ys[gu.ys.len() - 1]);
    // Page points per data unit (signed: the page Y axis points down).
    let sx = (xm.to_pt(x1) - xm.to_pt(x0)) / (x1 - x0);
    let sy = (ym.to_pt(y1) - ym.to_pt(y0)) / (y1 - y0);
    if !(sx.is_finite() && sy.is_finite() && sx != 0.0 && sy != 0.0) {
        return;
    }
    // Data components and magnitudes at the grid points.
    let mut cu = gu.clone();
    let mut cv = gv.clone();
    let mut mag = gu.clone();
    for k in 0..gu.z.len() {
        let (a, b) = (gu.z[k], gv.z[k]);
        (cu.z[k], cv.z[k], mag.z[k]) = match s.mode {
            VectorMode::AngleMagnitude => {
                let r = a.to_radians();
                (b * r.cos() / sx, -b * r.sin() / sy, b.abs())
            }
            VectorMode::Components => (a, b, a.hypot(b)),
        };
    }
    let lines = streamlines(&cu, &cv, (sx.abs(), sy.abs()), s.spacing.max(1.0));
    for line in lines {
        let pts: Vec<(Point, f64)> = line
            .iter()
            .map(|&(px, py)| {
                let p = Point::new(xm.to_pt(px), ym.to_pt(py));
                (p, mag.sample(px, py))
            })
            .filter(|(p, _)| p.is_finite())
            .collect();
        if pts.len() < 2 {
            continue;
        }
        // Runs of segments in one colour (the colour of the segment's middle).
        let mut run: Option<Color> = None;
        for w in pts.windows(2) {
            let c = color_of(plot, vd.color_range, (w[0].1 + w[1].1) / 2.0);
            let path = &mut groups.get(c).1;
            if run != Some(c) {
                path.move_to(w[0].0);
                run = Some(c);
            }
            path.line_to(w[1].0);
        }
        // Arrow marks along the line, the first half a spacing from the start.
        if s.arrow_spacing <= 0.0 || s.head_size <= 0.0 {
            continue;
        }
        let total: f64 = pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot()).sum();
        let mut next = s.arrow_spacing.min(total) / 2.0;
        let mut walked = 0.0;
        for w in pts.windows(2) {
            let seg = (w[1].0 - w[0].0).hypot();
            while seg > 0.0 && next <= walked + seg && next < total {
                let t = (next - walked) / seg;
                let tip = w[0].0.lerp(w[1].0, t);
                let dir = (w[1].0 - w[0].0) / seg;
                let c = color_of(plot, vd.color_range, w[0].1 + (w[1].1 - w[0].1) * t);
                push_head(&mut groups.get(c).2, tip, dir, s.head_size);
                next += s.arrow_spacing;
            }
            walked += seg;
        }
    }
}

/// Evenly spaced streamlines of the vector field with data components `u` and `v` (on the
/// same grid), as polylines in data coordinates. Integration and spacing work in page space:
/// `scale` is the page points per data unit along X and Y, `sep` the distance between lines in
/// points. Closed lines end with their first point.
pub(super) fn streamlines(u: &Grid, v: &Grid, scale: (f64, f64), sep: f64) -> Vec<Vec<XY>> {
    let (sx, sy) = scale;
    let (nx, ny) = (u.xs.len(), u.ys.len());
    let (x0, y0) = (u.xs[0], u.ys[0]);
    let (w, h) = ((u.xs[nx - 1] - x0) * sx, (u.ys[ny - 1] - y0) * sy);
    let usable = |v: f64| v.is_finite() && v > 0.0;
    // At most a million separation cells.
    if !(usable(w) && usable(h) && usable(sep)) || w / sep * h / sep >= 1e6 {
        return Vec::new();
    }
    let to_data = |p: Point| (x0 + p.x / sx, y0 + p.y / sy);
    let vmax =
        u.z.iter()
            .zip(&v.z)
            .map(|(a, b)| (a * sx).hypot(b * sy))
            .filter(|s| s.is_finite())
            .fold(0.0, f64::max);
    if vmax <= 0.0 {
        return Vec::new();
    }
    // The unit direction of the field at page point `p`; `None` where it (nearly) vanishes.
    let dir = |p: Point| -> Option<Vec2> {
        let (x, y) = to_data(p);
        let d = Vec2::new(u.sample(x, y) * sx, v.sample(x, y) * sy);
        let l = d.hypot();
        (l.is_finite() && l > vmax * 1e-6).then(|| d / l)
    };
    let inside = |p: Point| p.x >= 0.0 && p.x <= w && p.y >= 0.0 && p.y <= h;
    let step = sep / 5.0;
    // Steps along a line within which its own points do not count as collisions.
    let guard = 10isize;
    let mut occ = Occupancy::new(w, h, sep);
    let mut lines: Vec<Vec<Point>> = Vec::new();
    let trace = |seed: Point, occ: &mut Occupancy, id: usize| -> Option<Vec<Point>> {
        if !inside(seed) || dir(seed).is_none() || occ.near(seed, sep * 0.99, None) {
            return None;
        }
        occ.insert(seed, id, 0);
        let mut halves: [Vec<Point>; 2] = [Vec::new(), Vec::new()];
        let mut closed = false;
        let max_steps = (((w + h) * 20.0 / step) as isize).clamp(100, 100_000);
        for (half, sign) in [(0usize, 1.0), (1, -1.0)] {
            if closed {
                break;
            }
            let hh = step * sign;
            let mut p = seed;
            let mut arc = 0.0;
            for n in 1..max_steps {
                let Some(k1) = dir(p) else { break };
                let rk = || -> Option<Point> {
                    let k2 = dir(p + k1 * (hh / 2.0))?;
                    let k3 = dir(p + k2 * (hh / 2.0))?;
                    let k4 = dir(p + k3 * hh)?;
                    Some(p + (k1 + k2 * 2.0 + k3 * 2.0 + k4) * (hh / 6.0))
                };
                let Some(q) = rk() else { break };
                if !inside(q) {
                    break;
                }
                arc += step;
                if half == 0 && arc > 2.0 * sep && (q - seed).hypot() < step * 0.75 {
                    halves[0].push(seed);
                    closed = true;
                    break;
                }
                let s = n * if half == 0 { 1 } else { -1 };
                if occ.near(q, sep * 0.5, Some((id, s, guard))) {
                    break;
                }
                occ.insert(q, id, s);
                halves[half].push(q);
                p = q;
            }
        }
        let [fwd, back] = halves;
        let mut line: Vec<Point> = back.into_iter().rev().collect();
        line.push(seed);
        line.extend(fwd);
        Some(line).filter(|l| l.len() >= 3)
    };
    let (gx, gy) = ((w / sep).ceil() as usize, (h / sep).ceil() as usize);
    let mut grid_seeds = (0..gy).flat_map(|j| {
        (0..gx).map(move |i| Point::new((i as f64 + 0.5) * sep, (j as f64 + 0.5) * sep))
    });
    // Seeds start in the middle, so the first line runs through the centre of the field.
    let mut pending: Vec<Point> = vec![Point::new(w / 2.0, h / 2.0)];
    let mut from_line = 0;
    loop {
        if let Some(seed) = pending.pop() {
            let id = lines.len();
            if let Some(line) = trace(seed, &mut occ, id) {
                lines.push(line);
            }
            continue;
        }
        if from_line < lines.len() {
            // Candidates one separation to either side of every other point of the line.
            let line = &lines[from_line];
            for k in (1..line.len()).step_by(2).rev() {
                let t = line[k] - line[k - 1];
                let l = t.hypot();
                if l > 0.0 {
                    let n = Vec2::new(-t.y, t.x) / l * sep;
                    pending.push(line[k] + n);
                    pending.push(line[k] - n);
                }
            }
            from_line += 1;
            continue;
        }
        match grid_seeds.next() {
            Some(seed) => pending.push(seed),
            None => break,
        }
    }
    lines
        .into_iter()
        .map(|l| l.into_iter().map(to_data).collect())
        .collect()
}

/// Points of the streamlines so far, bucketed in square cells of the separation.
struct Occupancy {
    cell: f64,
    cols: usize,
    rows: usize,
    /// Per cell: (line, step along the line, point).
    cells: Vec<Vec<(usize, isize, Point)>>,
}

impl Occupancy {
    fn new(w: f64, h: f64, cell: f64) -> Self {
        let cols = (w / cell).ceil() as usize + 1;
        let rows = (h / cell).ceil() as usize + 1;
        Self {
            cell,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
        }
    }

    fn index(&self, p: Point) -> (usize, usize) {
        let c = ((p.x / self.cell).floor().max(0.0) as usize).min(self.cols - 1);
        let r = ((p.y / self.cell).floor().max(0.0) as usize).min(self.rows - 1);
        (c, r)
    }

    fn insert(&mut self, p: Point, line: usize, step: isize) {
        let (c, r) = self.index(p);
        self.cells[r * self.cols + c].push((line, step, p));
    }

    /// `true` if a point lies within `dist` of `p`. With `own = (line, step, guard)`, points
    /// of that line count only if they are more than `guard` steps from both `step` and the
    /// seed (a line coming back to its seed is closed by the caller instead).
    fn near(&self, p: Point, dist: f64, own: Option<(usize, isize, isize)>) -> bool {
        let (c, r) = self.index(p);
        let reach = (dist / self.cell).ceil() as usize;
        for rr in r.saturating_sub(reach)..=(r + reach).min(self.rows - 1) {
            for cc in c.saturating_sub(reach)..=(c + reach).min(self.cols - 1) {
                for &(line, s, q) in &self.cells[rr * self.cols + cc] {
                    if let Some((id, step, guard)) = own
                        && line == id
                        && ((s - step).abs() <= guard || s.abs() <= guard)
                    {
                        continue;
                    }
                    if (q - p).hypot() < dist {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
        (0..n)
            .map(|k| a + (b - a) * k as f64 / (n - 1) as f64)
            .collect()
    }

    /// A uniform field: every streamline is straight, along the field direction, and the lines
    /// cover the area.
    #[test]
    fn uniform_field_gives_straight_lines() {
        let v = linspace(0.0, 1.0, 11);
        let u = grid_of(&v, &v, |_, _| 1.0);
        let w = grid_of(&v, &v, |_, _| 0.5);
        let lines = streamlines(&u, &w, (200.0, 200.0), 20.0);
        assert!(lines.len() >= 5, "{} lines", lines.len());
        for line in &lines {
            let (a, b) = (line[0], line[line.len() - 1]);
            assert!(b.0 > a.0, "runs along +X");
            for p in line {
                // Distance from the line through a with direction (1, 0.5).
                let d = ((p.0 - a.0) * 0.5 - (p.1 - a.1)).abs() / 1.25f64.sqrt();
                assert!(d < 1e-9, "{p:?} off the line from {a:?}");
            }
        }
        // Neighbouring lines are about one separation (0.1 data units) apart: offsets
        // perpendicular to the flow, sorted.
        let mut offs: Vec<f64> = lines
            .iter()
            .filter(|l| l.len() > 10)
            .map(|l| (l[0].0 * 0.5 - l[0].1) / 1.25f64.sqrt())
            .collect();
        offs.sort_by(f64::total_cmp);
        offs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        for w in offs.windows(2) {
            let gap = w[1] - w[0];
            assert!(gap > 0.05 && gap < 0.2, "gap {gap}");
        }
    }

    /// A rotation u = −y, v = x: streamlines are circles about the origin (closed inside the
    /// grid), counter-clockwise.
    #[test]
    fn rotational_field_gives_circles() {
        let v = linspace(-1.0, 1.0, 21);
        let u = grid_of(&v, &v, |_, y| -y);
        let w = grid_of(&v, &v, |x, _| x);
        let lines = streamlines(&u, &w, (150.0, 150.0), 15.0);
        let mut closed = 0;
        for line in &lines {
            let r: Vec<f64> = line.iter().map(|p| p.0.hypot(p.1)).collect();
            let mean = r.iter().sum::<f64>() / r.len() as f64;
            let spread = r.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max);
            if mean < 0.15 {
                continue;
            }
            assert!(spread / mean < 0.01, "radius {mean} varies by {spread}");
            if line.first() == line.last() && mean < 0.95 {
                closed += 1;
            }
            // Counter-clockwise: the cross product of radius and direction is positive.
            let (a, b) = (line[0], line[1]);
            assert!(a.0 * (b.1 - a.1) - a.1 * (b.0 - a.0) > 0.0);
        }
        assert!(closed >= 4, "{closed} closed circles of {}", lines.len());
    }

    #[test]
    fn spacing_of_grid_and_scattered_points() {
        let grid: Vec<Point> = (0..12)
            .map(|k| Point::new(f64::from(k % 4) * 30.0, f64::from(k / 4) * 20.0))
            .collect();
        assert!((grid_spacing(&grid) - 20.0).abs() < 1e-9);
        let scattered = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 13.0),
            Point::new(37.0, 100.0),
            Point::new(71.0, 52.0),
        ];
        assert!((grid_spacing(&scattered) - 50.0).abs() < 1e-9);
        assert_eq!(grid_spacing(&[Point::new(1.0, 1.0)]), 20.0);
    }
}
