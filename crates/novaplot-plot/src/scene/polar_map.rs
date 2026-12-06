//! Polar map (pole figure) plots in a polar layer: the Z column over a regular φ (X) / χ (Y)
//! grid, every grid cell an annular sector filled with its colour map colour.
//!
//! The cell edges lie halfway between neighbouring grid values (half a step beyond the outer
//! ones, never below χ = 0); arcs are cut into steps of at most [`ARC_STEP`] degrees. When the
//! φ values cover the full circle (the last value repeats the first one turn later, or one more
//! step reaches it), the cells wrap around: the first and last columns meet and the circle is
//! closed. Contour lines are computed on the (φ, χ) grid with the contour code of the
//! heatmaps and mapped through the layer's projection. The radius of χ follows
//! [`crate::pole::PoleProjection`] (see [`PolarMap::radius_of`]).

use novaplot_render::kurbo::{BezPath, Cap};
use novaplot_render::{ObjectId, Primitive};

use super::axes::PlotData;
use super::contour::{ColorGroups, Grid, cell_edges, contour_lines, detect_grid};
use super::polar::{ARC_STEP, PolarMap};
use super::{polyline, push_line};
use crate::graph::{ContourLineColor, Layer, PlotKind};
use crate::pole::PoleGrid;

/// The intensities of XYZ data as a pole figure grid: `phi` in the angle unit of `unit`
/// degrees each, `chi` in degrees. Fails like a heatmap for data that is not on a regular grid.
pub fn pole_grid(
    phi: &[f64],
    chi: &[f64],
    intensity: &[f64],
    unit: f64,
) -> Result<PoleGrid, String> {
    let g = detect_grid(phi, chi, intensity).map_err(|e| e.message(PlotKind::PolarMap))?;
    Ok(PoleGrid {
        phi: g.xs.iter().map(|x| x * unit).collect(),
        chi: g.ys,
        intensity: g.z,
    })
}

/// The first polar map plot among `data`, which sets the χ range and projection of its layer.
pub(super) fn pole_plot<'p, 'a>(data: &'p [PlotData<'a>]) -> Option<&'p PlotData<'a>> {
    data.iter().find(|d| d.plot.kind == PlotKind::PolarMap)
}

/// The radial (χ) range of a layer with the polar map plot `d`: from the radial axis minimum
/// (else 0) to the plot's χ max, else the radial axis maximum, else the largest χ of the data.
pub(super) fn chi_range(layer: &Layer, d: &PlotData) -> (f64, f64) {
    let ra = &layer.polar.radial;
    let ok = |v: &f64| v.is_finite() && (0.0..=180.0).contains(v);
    let data_max = d
        .field
        .as_ref()
        .and_then(|f| f.grid.as_ref().ok())
        .and_then(|g| g.ys.last().copied())
        .or_else(|| d.y[..d.len].iter().copied().filter(ok).reduce(f64::max));
    let lo = ra.min.filter(ok).unwrap_or(0.0);
    let hi = d
        .plot
        .pole
        .chi_max
        .filter(ok)
        .or(ra.max.filter(ok))
        .or(data_max.filter(ok))
        .unwrap_or(90.0);
    if hi > lo { (lo, hi) } else { (lo, lo + 1.0) }
}

/// How many φ columns of ascending `phi` (degrees, at least two) are drawn, and whether they
/// wrap around the circle. A last value one turn after the first is left out (it is the first).
fn phi_columns(phi: &[f64]) -> (usize, bool) {
    let n = phi.len();
    let span = phi[n - 1] - phi[0];
    if (span - 360.0).abs() < 1e-6 {
        return (n - 1, true);
    }
    let step = span / (n - 1) as f64;
    (n, span + step >= 360.0 - step * 1e-3)
}

/// Cell edges in φ (degrees) of the first `m` values of `phi`: halfway between neighbours,
/// across the seam to the other end when the columns wrap around.
fn phi_edges(phi: &[f64], m: usize, wrap: bool) -> Vec<f64> {
    if !wrap || m < 2 {
        return cell_edges(&phi[..m.max(2)]);
    }
    let mut e = Vec::with_capacity(m + 1);
    e.push((phi[m - 1] - 360.0 + phi[0]) / 2.0);
    e.extend(phi[..m].windows(2).map(|w| (w[0] + w[1]) / 2.0));
    e.push(e[0] + 360.0);
    e
}

/// The annular sector from angle `a0` to `a1` (degrees) between distances `d0` and `d1`
/// points from the centre, arcs cut into steps of at most [`ARC_STEP`] degrees.
/// The row of the grid at χ = 0 (the pole), if the χ values contain it.
fn pole_row(ys: &[f64]) -> Option<usize> {
    ys.iter().position(|y| y.abs() < 1e-9)
}

/// Mean of the finite values of row `j` over the first `cols` φ columns.
fn row_mean(g: &Grid, j: usize, cols: usize) -> Option<f64> {
    let v: Vec<f64> = (0..cols)
        .map(|i| g.at(i, j))
        .filter(|v| v.is_finite())
        .collect();
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

pub(super) fn sector_path(map: &PolarMap, a0: f64, a1: f64, d0: f64, d1: f64) -> BezPath {
    let n = ((a1 - a0).abs() / ARC_STEP).ceil().clamp(1.0, 360.0) as usize;
    let angle = |k: usize| a0 + (a1 - a0) * k as f64 / n as f64;
    let mut path = BezPath::new();
    path.move_to(map.at(a0, d1));
    for k in 1..=n {
        path.line_to(map.at(angle(k), d1));
    }
    if d0 > 0.0 {
        for k in (0..=n).rev() {
            path.line_to(map.at(angle(k), d0));
        }
    } else {
        path.line_to(map.center);
    }
    path.close_path();
    path
}

/// Draws polar map plot `d` (its grid in [`PlotData::field`]) with the mapping `map`.
pub(super) fn draw(out: &mut Vec<Primitive>, d: &PlotData, map: &PolarMap, id: ObjectId) {
    let plot = d.plot;
    let Some(f) = &d.field else { return };
    let (Ok(g), Some(range)) = (&f.grid, f.color_range) else {
        return;
    };
    let m = &plot.modifiers;
    let phi: Vec<f64> = g.xs.iter().map(|x| x * map.unit).collect();
    let (cols, wrap) = phi_columns(&phi);
    let pe = phi_edges(&phi, cols, wrap);
    let ce: Vec<f64> = cell_edges(&g.ys).into_iter().map(|c| c.max(0.0)).collect();
    // χ = 0 is one point (the pole) whatever φ: its row is drawn as one disc with the row's
    // mean, and the contours see that mean there, so they do not all meet in the centre.
    let pole = pole_row(&g.ys).and_then(|j| row_mean(g, j, cols).map(|m| (j, m)));
    let mut groups = ColorGroups::default();
    for j in 0..g.ys.len() {
        let (d0, d1) = (map.radius_of(ce[j]), map.radius_of(ce[j + 1]));
        if !(d0.is_finite() && d1.is_finite()) {
            continue;
        }
        if let Some((pj, mean)) = pole
            && pj == j
        {
            if let Some(c) = m.color_of(mean, range) {
                // The whole disc when φ goes round, else the φ span of the data.
                let end = if wrap { pe[0] + 360.0 } else { pe[cols] };
                let path = sector_path(map, pe[0], end, 0.0, d1);
                groups.path(c).extend(path.elements().iter().copied());
            }
            continue;
        }
        for i in 0..cols {
            let Some(c) = m.color_of(g.at(i, j), range) else {
                continue;
            };
            let path = sector_path(map, pe[i], pe[i + 1], d0.max(0.0), d1);
            groups.path(c).extend(path.elements().iter().copied());
        }
    }
    // The outlines in the same colour seal the anti-aliased seams between the cells.
    groups.draw(out, id, Some(0.5));

    let cs = &plot.contour;
    if !plot.pole.contours || f.levels.is_empty() {
        return;
    }
    // Contours of the wrapped grid also cross the seam between the last and first column.
    let mut xs = phi[..cols].to_vec();
    let mut z = Vec::with_capacity((cols + 1) * g.ys.len());
    for j in 0..g.ys.len() {
        let row: Vec<f64> = match pole {
            Some((pj, mean)) if pj == j => vec![mean; cols],
            _ => (0..cols).map(|i| g.at(i, j)).collect(),
        };
        if wrap {
            z.extend(row.iter().chain(row.first()));
        } else {
            z.extend(row);
        }
    }
    if wrap {
        xs.push(phi[0] + 360.0);
    }
    let grid = Grid {
        xs,
        ys: g.ys.clone(),
        z,
    };
    for &level in &f.levels {
        let mut path = BezPath::new();
        for line in contour_lines(&grid, level) {
            let pts: Vec<_> = line
                .iter()
                .map(|&(a, chi)| map.at(a, map.radius_of(chi)))
                .collect();
            if pts.len() >= 2 && pts.iter().all(|p| p.is_finite()) {
                path.extend(polyline(&pts).elements().iter().copied());
            }
        }
        let mut line = cs.line.clone();
        if cs.line_color == ContourLineColor::ByLevel
            && let Some(c) = m.color_of(level, range)
        {
            line.color = c;
        }
        push_line(out, path, &line, Cap::Butt, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_circles_wrap() {
        let every5: Vec<f64> = (0..72).map(|i| i as f64 * 5.0).collect();
        assert_eq!(phi_columns(&every5), (72, true));
        let with_end: Vec<f64> = (0..=72).map(|i| i as f64 * 5.0).collect();
        assert_eq!(phi_columns(&with_end), (72, true));
        assert_eq!(phi_columns(&[0.0, 30.0, 60.0, 90.0]), (4, false));
        let e = phi_edges(&every5, 72, true);
        assert_eq!((e[0], e[1], e[72]), (-2.5, 2.5, 357.5));
        assert_eq!(
            phi_edges(&[0.0, 30.0, 60.0], 3, false),
            [-15.0, 15.0, 45.0, 75.0]
        );
    }
}
