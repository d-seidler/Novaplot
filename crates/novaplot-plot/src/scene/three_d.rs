//! 3D layers: the box with its walls, grids and axes, and surface, wireframe, 3D scatter and
//! 3D bar plots, projected onto the page and depth-sorted (see [`crate::three_d`]).
//!
//! Everything is drawn as ordinary 2-D primitives, so every export format shows the same
//! picture. Surface cells of coarse grids are split into smaller bilinear patches, which gives
//! smoother colours and shading and keeps the back-to-front order of the painter's algorithm
//! right on strongly curved cells.

mod map;
mod painter;

use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape as _};
use novaplot_render::{ObjectId, Primitive};
use novaplot_text::{Anchor, measure};

use super::axes::{AxisMap, PlotData};
use super::contour::{Grid, cell_edges};
use super::polar::anchor_towards;
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line, text_style};
use crate::axis::{AxisSide, NumberFormat, Scale};
use crate::graph::{Graph, Layer, Plot, PlotKind, PlotRole};
use crate::three_d::{ThreeDAxes, ThreeDAxis};
use crate::ticks::{TickFormatter, TickSet, compute_ticks, nice_step};

pub use map::{Projected, ThreeDMap};
use map::{cross, dot, normalize};
use painter::{Painter, Shape, Style};

/// Surface cells are split until a side of the grid has about this many patches.
const SURFACE_PATCHES: usize = 24;
/// Most patches per cell side.
const MAX_SPLIT: usize = 4;
/// Colour steps of the colour map used for faces (neighbouring faces of one step merge).
const FACE_LEVELS: f64 = 128.0;
/// Colour steps for lines and symbols.
const LINE_LEVELS: f64 = 48.0;
/// Steps of the shading factor.
const SHADE_LEVELS: f64 = 32.0;

/// `true` if the layer has a visible 3D plot, which makes it a 3D layer.
pub(super) fn is_3d(layer: &Layer) -> bool {
    layer.plots.iter().any(|p| p.visible && p.kind.is_3d())
}

/// An axis of the box: settings, path segment, and its range, ticks and labels.
struct AxisInfo<'a> {
    axis: &'a ThreeDAxis,
    seg: &'static str,
    range: (f64, f64),
    ticks: TickSet,
    labels: Vec<(f64, String)>,
}

/// Draws a 3D layer (counterpart of `axes::draw_layer`).
pub(super) fn draw_3d_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let tp = lp.child("three_d");
    let ta = &layer.three_d;
    let mut rect = super::axes::layer_rect(b, layer, done, li);
    let outer = rect;
    let data: Vec<PlotData> = layer
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && p.kind.is_3d())
        .map(|(i, p)| super::axes::plot_data(b, i, p))
        .collect();
    // Z of 3D scatter plots, per row (a missing Z column puts the points on Z = 0).
    let zs: Vec<Arc<[f64]>> = data
        .iter()
        .map(|d| {
            (!d.plot.z_column.is_empty())
                .then(|| b.data.values(&d.plot.source, &d.plot.z_column))
                .flatten()
                .unwrap_or_else(|| vec![0.0; d.len].into())
        })
        .collect();

    let extents = data_extents(&data, &zs);
    let axes: [AxisInfo; 3] = std::array::from_fn(|k| {
        let axis = [&ta.x, &ta.y, &ta.z][k];
        let range = axis_range(axis, extents[k]);
        let minor = usize::try_from(axis.minor_count.clamp(0, 20)).unwrap_or(0);
        let target = usize::try_from(axis.ticks.clamp(1, 20)).unwrap_or(5);
        let ticks = compute_ticks(Scale::Linear, range.0, range.1, None, minor, target);
        let fmt = TickFormatter::new(&ticks, NumberFormat::Auto, None, Scale::Linear, "", "");
        let (lo, hi) = (range.0.min(range.1), range.0.max(range.1));
        let tol = (hi - lo) * 1e-9;
        let labels = ticks
            .major
            .iter()
            .filter(|v| **v >= lo - tol && **v <= hi + tol)
            .map(|v| (*v, fmt.format(*v)))
            .collect();
        AxisInfo {
            axis,
            seg: ["x", "y", "z"][k],
            range,
            ticks,
            labels,
        }
    });
    let titles = axis_titles(b, ta, &data);

    let bars = super::colorbar::layout(b, layer, &data, &mut rect, true, 0.0);

    // Room for tick labels and titles around the box.
    let gap = ta.tick_length.max(0.0) + ta.label_offset.max(0.0);
    let (mut lab_w, mut lab_h) = (0.0f64, 0.0f64);
    let mut title_h = 0.0f64;
    for (a, title) in axes.iter().zip(&titles) {
        if a.axis.labels_visible {
            let style = text_style(&a.axis.font);
            for (_, t) in &a.labels {
                let m = measure(t, &style);
                lab_w = lab_w.max(m.width);
                lab_h = lab_h.max(m.height);
            }
        }
        if !title.is_empty() {
            title_h = title_h.max(measure(title, &text_style(&a.axis.title_font)).height);
        }
    }
    let inset_x = gap + lab_w + title_h + 4.0;
    let inset_y = gap + lab_h + title_h + 4.0;
    let avail = Rect::new(
        rect.x0 + inset_x.min(rect.width() * 0.3),
        rect.y0 + inset_y.min(rect.height() * 0.3),
        rect.x1 - inset_x.min(rect.width() * 0.3),
        rect.y1 - inset_y.min(rect.height() * 0.3),
    );
    let ranges = [axes[0].range, axes[1].range, axes[2].range];
    let map = ThreeDMap::new(ta, ranges, avail);

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, outer.to_path(0.1), layer.background.color, id);
    }
    let geometry = LayerGeometry {
        rect,
        x: AxisMap::new(ranges[0].0, ranges[0].1, Scale::Linear, rect.x0, rect.x1),
        y: AxisMap::new(ranges[1].0, ranges[1].1, Scale::Linear, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: axes[0].ticks.step,
        y_step: axes[1].ticks.step,
        polar: None,
        ternary: None,
        three_d: Some(map),
    };
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    let sides = BoxSides::of(&map);
    draw_walls(b, out, &map, &sides, ta, &axes, &tp);

    let mut painter = Painter::default();
    let mut warnings = Vec::new();
    for (d, z) in data.iter().zip(&zs) {
        let pp = lp.child(format!("plot:{}", d.index));
        let id = b.id(&pp);
        if let Some(text) = d.field.as_ref().and_then(|f| f.warning(d.plot.kind)) {
            warnings.push((id, text.clone()));
            b.warnings.push((pp, text));
            continue;
        }
        let range = color_range(d, z);
        let grid = d.field.as_ref().and_then(|f| f.grid.as_ref().ok());
        match (d.plot.kind, grid) {
            (PlotKind::Surface, Some(g)) => add_surface(&mut painter, &map, d, g, range, id),
            (PlotKind::Wireframe, Some(g)) => add_wireframe(&mut painter, &map, d, g, range, id),
            (PlotKind::Bars3D, Some(g)) => add_bars(&mut painter, &map, d, g, range, id),
            (PlotKind::Scatter3D, _) => add_scatter(
                &mut painter,
                &map,
                d,
                z,
                range,
                id,
                b.front_rows(li, d.index, &pp),
            ),
            _ => {}
        }
    }
    painter.finish(out);

    if ta.front_edges {
        let mut path = BezPath::new();
        for (a, c) in sides.edges(&map) {
            if !sides.is_back_edge(a, c) {
                path.move_to(map.project_box(a).page);
                path.line_to(map.project_box(c).page);
            }
        }
        let id = b.id(&tp.child("frame"));
        push_line(out, path, &ta.frame, Cap::Butt, id);
    }
    draw_axes(b, out, &map, &sides, ta, &axes, &titles, &tp);

    let warn_font = crate::style::Font {
        color: novaplot_core::Color::rgb(0xb0, 0x20, 0x20),
        ..crate::style::Font::sized(9.0)
    };
    for (k, (id, text)) in warnings.iter().enumerate() {
        let pos = rect.center() + (0.0, k as f64 * warn_font.size * 1.5);
        draw_text(out, pos, Anchor::Center, text, &warn_font, 0.0, *id);
    }
    super::colorbar::draw(b, out, &bars, rect, &lp);
    if layer.legend.visible {
        super::legend::draw_legend(b, out, graph, li, rect, &lp);
    }
    geometry
}

/// Smallest and largest X, Y and Z of the drawn plots: grid values (cell edges for bars, so
/// whole bars fit, which also stand on zero), and the rows of scatter plots.
fn data_extents(data: &[PlotData], zs: &[Arc<[f64]>]) -> [Option<(f64, f64)>; 3] {
    let mut ext = [None; 3];
    let mut add = |k: usize, v: f64| {
        if v.is_finite() {
            ext[k] = Some(match ext[k] {
                None => (v, v),
                Some((lo, hi)) => (f64::min(lo, v), f64::max(hi, v)),
            });
        }
    };
    for (d, z) in data.iter().zip(zs) {
        if d.plot.kind == PlotKind::Scatter3D {
            for i in 0..d.len {
                let zi = z.get(i).copied().unwrap_or(f64::NAN);
                if d.x[i].is_finite() && d.y[i].is_finite() && zi.is_finite() {
                    add(0, d.x[i]);
                    add(1, d.y[i]);
                    add(2, zi);
                }
            }
            continue;
        }
        let Some(g) = d.field.as_ref().and_then(|f| f.grid.as_ref().ok()) else {
            continue;
        };
        let (xs, ys) = if d.plot.kind == PlotKind::Bars3D {
            add(2, 0.0);
            (cell_edges(&g.xs), cell_edges(&g.ys))
        } else {
            (g.xs.clone(), g.ys.clone())
        };
        for v in [xs[0], xs[xs.len() - 1]] {
            add(0, v);
        }
        for v in [ys[0], ys[ys.len() - 1]] {
            add(1, v);
        }
        if let Some((lo, hi)) = g.z_range() {
            add(2, lo);
            add(2, hi);
        }
    }
    ext
}

/// Range of an axis: its own start and end, else the data extent widened to ticks.
fn axis_range(axis: &ThreeDAxis, extent: Option<(f64, f64)>) -> (f64, f64) {
    let (mut lo, mut hi) = match extent {
        Some((a, b)) if b > a => (a, b),
        Some((a, _)) => crate::ticks::auto_range(Some((a, a)), Scale::Linear, 0.0),
        None => (0.0, 1.0),
    };
    let target = usize::try_from(axis.ticks.clamp(1, 20)).unwrap_or(5);
    let step = nice_step(hi - lo, target);
    let snap = |v: f64, up: bool| {
        let q = v / step;
        let r = q.round();
        if (q - r).abs() < 1e-9 {
            r * step
        } else if up {
            q.ceil() * step
        } else {
            q.floor() * step
        }
    };
    if axis.min.is_none() {
        lo = snap(lo, false);
    }
    if axis.max.is_none() {
        hi = snap(hi, true);
    }
    if let Some(v) = axis.min.filter(|v| v.is_finite()) {
        lo = v;
    }
    if let Some(v) = axis.max.filter(|v| v.is_finite()) {
        hi = v;
    }
    if hi == lo { (lo, lo + 1.0) } else { (lo, hi) }
}

/// Titles of the X, Y and Z axes: the axis's own title, else the long name (or short name) of
/// the column of the first drawn plot, else X, Y and Z.
fn axis_titles(b: &Builder, ta: &ThreeDAxes, data: &[PlotData]) -> [String; 3] {
    let own = [&ta.x.title, &ta.y.title, &ta.z.title];
    let first = data.first().map(|d| d.plot);
    let column = |k: usize| -> Option<String> {
        let p = first?;
        let (sheet, col) = match k {
            0 => (p.sheet_of(PlotRole::X), p.column_of(PlotRole::X)),
            1 => (p.sheet_of(PlotRole::Y), p.column_of(PlotRole::Y)),
            _ => (p.source.as_str(), p.z_column.as_str()),
        };
        if col.is_empty() {
            return None;
        }
        let long = b.data.label(sheet, col).map(|l| l.0).unwrap_or_default();
        Some(if long.is_empty() {
            col.to_owned()
        } else {
            long
        })
    };
    std::array::from_fn(|k| {
        if !own[k].is_empty() {
            own[k].clone()
        } else {
            column(k).unwrap_or_else(|| ["X", "Y", "Z"][k].to_owned())
        }
    })
}

/// The range the colour map spans for a plot coloured by Z (`None`: not coloured by Z).
fn color_range(d: &PlotData, z: &[f64]) -> Option<(f64, f64)> {
    if !d.plot.surface.color_by_z {
        return None;
    }
    match &d.field {
        Some(f) => f.color_range,
        None => d.plot.modifiers.color_range(z),
    }
}

/// Colour of value `v` from the plot's colour map, in `levels` steps.
fn z_color(
    plot: &Plot,
    range: Option<(f64, f64)>,
    v: f64,
    levels: f64,
) -> Option<novaplot_core::Color> {
    let t = plot.modifiers.color_fraction(v, range?)?;
    Some(plot.modifiers.color_at((t * levels).round() / levels))
}

/// `c` darkened by the shading factor `f` (0 … 1).
fn shade(c: novaplot_core::Color, f: f64) -> novaplot_core::Color {
    let ch = |v: u8| (f64::from(v) * f).round().clamp(0.0, 255.0) as u8;
    novaplot_core::Color::rgba(ch(c.r), ch(c.g), ch(c.b), c.a)
}

/// Shading factor of a face with normal `n` (box coordinates): Lambert's cosine law, lit
/// from both sides, with the plot's shading strength.
fn shading(map: &ThreeDMap, plot: &Plot, n: [f64; 3]) -> f64 {
    let lambert = dot(normalize(n), map.light()).abs();
    let f = 1.0 - plot.surface.shading_fraction() * (1.0 - lambert);
    (f * SHADE_LEVELS).round() / SHADE_LEVELS
}

/// Adds a filled face in colour `c`, with the plot's mesh lines on the sides in `edges`.
#[allow(clippy::too_many_arguments)]
fn add_face(
    painter: &mut Painter,
    map: &ThreeDMap,
    d: &PlotData,
    corners: &[[f64; 3]],
    c: novaplot_core::Color,
    edges: u8,
    key: f64,
    id: ObjectId,
) {
    let mesh = &d.plot.surface.mesh;
    let style = painter.style((d.index, 0, [c.r, c.g, c.b, c.a]), || {
        let edge = (mesh.visible && mesh.width > 0.0).then(|| mesh.clone());
        (Style::Face { fill: c, edge }, id)
    });
    let mut pts = [Point::ZERO; 4];
    for (p, b) in pts.iter_mut().zip(corners) {
        *p = map.project_box(*b).page;
    }
    let n = corners.len().min(4) as u8;
    painter.push(key, style, Shape::Face { pts, n, edges });
}

/// A surface: every grid cell (split into patches on coarse grids) as a shaded face coloured
/// by its mean Z; the mesh along the grid lines.
fn add_surface(
    painter: &mut Painter,
    map: &ThreeDMap,
    d: &PlotData,
    g: &Grid,
    range: Option<(f64, f64)>,
    id: ObjectId,
) {
    let (nx, ny) = (g.xs.len(), g.ys.len());
    let cells = (nx - 1).max(ny - 1).max(1);
    let k = (SURFACE_PATCHES / cells).clamp(1, MAX_SPLIT);
    let plot = d.plot;
    let flat = plot.fill.color.with_alpha(255);
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let z = [
                g.at(i, j),
                g.at(i + 1, j),
                g.at(i + 1, j + 1),
                g.at(i, j + 1),
            ];
            if !z.iter().all(|v| v.is_finite()) {
                continue;
            }
            let at = |u: f64, v: f64| {
                let x = g.xs[i] + u * (g.xs[i + 1] - g.xs[i]);
                let y = g.ys[j] + v * (g.ys[j + 1] - g.ys[j]);
                let zz =
                    (1.0 - v) * ((1.0 - u) * z[0] + u * z[1]) + v * ((1.0 - u) * z[3] + u * z[2]);
                (map.to_box(x, y, zz), zz)
            };
            for sj in 0..k {
                for si in 0..k {
                    let (u0, u1) = (si as f64 / k as f64, (si + 1) as f64 / k as f64);
                    let (v0, v1) = (sj as f64 / k as f64, (sj + 1) as f64 / k as f64);
                    let c = [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)];
                    let corners = [c[0].0, c[1].0, c[2].0, c[3].0];
                    let zc = (c[0].1 + c[1].1 + c[2].1 + c[3].1) / 4.0;
                    let diag1: [f64; 3] = std::array::from_fn(|q| corners[2][q] - corners[0][q]);
                    let diag2: [f64; 3] = std::array::from_fn(|q| corners[3][q] - corners[1][q]);
                    let f = shading(map, plot, cross(diag1, diag2));
                    let base = z_color(plot, range, zc, FACE_LEVELS).unwrap_or(flat);
                    // Grid lines once each: the low sides of every cell, the high sides of the
                    // last row and column.
                    let mut edges = 0u8;
                    if sj == 0 {
                        edges |= 1;
                    }
                    if si == k - 1 && i == nx - 2 {
                        edges |= 2;
                    }
                    if sj == k - 1 && j == ny - 2 {
                        edges |= 4;
                    }
                    if si == 0 {
                        edges |= 8;
                    }
                    let centre: [f64; 3] =
                        std::array::from_fn(|q| corners.iter().map(|p| p[q]).sum::<f64>() / 4.0);
                    let key = map.sort_key(centre);
                    add_face(painter, map, d, &corners, shade(base, f), edges, key, id);
                }
            }
        }
    }
}

/// A wireframe: the grid lines of the surface, coloured by Z or in the plot's line style.
fn add_wireframe(
    painter: &mut Painter,
    map: &ThreeDMap,
    d: &PlotData,
    g: &Grid,
    range: Option<(f64, f64)>,
    id: ObjectId,
) {
    let plot = d.plot;
    if !plot.line.visible {
        return;
    }
    let (nx, ny) = (g.xs.len(), g.ys.len());
    let mut segment = |(i0, j0): (usize, usize), (i1, j1): (usize, usize)| {
        let (za, zb) = (g.at(i0, j0), g.at(i1, j1));
        if !(za.is_finite() && zb.is_finite()) {
            return;
        }
        let a = map.to_box(g.xs[i0], g.ys[j0], za);
        let c = map.to_box(g.xs[i1], g.ys[j1], zb);
        let col = z_color(plot, range, (za + zb) / 2.0, LINE_LEVELS).unwrap_or(plot.line.color);
        let style = painter.style((d.index, 1, [col.r, col.g, col.b, col.a]), || {
            let line = crate::style::LineStyle {
                color: col,
                ..plot.line.clone()
            };
            (Style::Line(line), id)
        });
        let mid: [f64; 3] = std::array::from_fn(|q| (a[q] + c[q]) / 2.0);
        let shape = Shape::Segment(map.project_box(a).page, map.project_box(c).page);
        painter.push(map.sort_key(mid), style, shape);
    };
    for j in 0..ny {
        for i in 0..nx {
            if i + 1 < nx {
                segment((i, j), (i + 1, j));
            }
            if j + 1 < ny {
                segment((i, j), (i, j + 1));
            }
        }
    }
}

/// 3D bars: a box from zero (or the nearest end of the Z range) to Z at every grid point, as
/// wide as the plot's column width; only the faces turned to the viewer are drawn.
fn add_bars(
    painter: &mut Painter,
    map: &ThreeDMap,
    d: &PlotData,
    g: &Grid,
    range: Option<(f64, f64)>,
    id: ObjectId,
) {
    let plot = d.plot;
    let (ex, ey) = (cell_edges(&g.xs), cell_edges(&g.ys));
    let w = (plot.column_width / 100.0).clamp(0.01, 1.0);
    let (zlo, zhi) = map.ranges[2];
    let base = 0f64.clamp(zlo.min(zhi), zlo.max(zhi));
    let flat = plot.fill.color.with_alpha(255);
    let toward = map.toward_viewer();
    let camera = map.distance.map(|dist| toward.map(|t| t * dist));
    for j in 0..g.ys.len() {
        for i in 0..g.xs.len() {
            let z = g.at(i, j);
            if !z.is_finite() || z == base {
                continue;
            }
            let (x, y) = (g.xs[i], g.ys[j]);
            let lo = map.to_box(x - (x - ex[i]) * w, y - (y - ey[j]) * w, base.min(z));
            let hi = map.to_box(
                x + (ex[i + 1] - x) * w,
                y + (ey[j + 1] - y) * w,
                base.max(z),
            );
            let corner = |bits: usize| -> [f64; 3] {
                std::array::from_fn(|q| if bits & (1 << q) != 0 { hi[q] } else { lo[q] })
            };
            let centre: [f64; 3] = std::array::from_fn(|q| (lo[q] + hi[q]) / 2.0);
            let key = map.sort_key(centre);
            let base_color = z_color(plot, range, z, FACE_LEVELS).unwrap_or(flat);
            // Each face: the axis it is normal to, its side, and its corners in order.
            for axis in 0..3 {
                for side in [0usize, 1] {
                    let mut normal = [0.0; 3];
                    normal[axis] = if side == 1 { 1.0 } else { -1.0 };
                    let mid: [f64; 3] = std::array::from_fn(|q| {
                        if q == axis {
                            if side == 1 { hi[q] } else { lo[q] }
                        } else {
                            centre[q]
                        }
                    });
                    let to_eye = match camera {
                        Some(c) => std::array::from_fn(|q| c[q] - mid[q]),
                        None => toward,
                    };
                    if dot(normal, to_eye) <= 1e-12 {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let fixed = side << axis;
                    let corners = [
                        corner(fixed),
                        corner(fixed | 1 << u),
                        corner(fixed | 1 << u | 1 << v),
                        corner(fixed | 1 << v),
                    ];
                    let c = shade(base_color, shading(map, plot, normal));
                    add_face(painter, map, d, &corners, c, 0b1111, key, id);
                }
            }
        }
    }
}

/// 3D scatter: a symbol at every row, coloured by Z, with drop lines to the floor.
fn add_scatter(
    painter: &mut Painter,
    map: &ThreeDMap,
    d: &PlotData,
    z: &[f64],
    range: Option<(f64, f64)>,
    id: ObjectId,
    split: Option<(&[usize], ObjectId)>,
) {
    let plot = d.plot;
    let s = &plot.symbol;
    let drop = &plot.drop_lines.vertical;
    let floor = -map.half[2];
    for i in 0..d.len {
        let zi = z.get(i).copied().unwrap_or(f64::NAN);
        if !(d.x[i].is_finite() && d.y[i].is_finite() && zi.is_finite()) {
            continue;
        }
        let front = split.filter(|(rows, _)| rows.binary_search(&i).is_ok());
        let id = front.map_or(id, |(_, id)| id);
        let style_offset = if front.is_some() { 4 } else { 0 };
        let p = map.to_box(d.x[i], d.y[i], zi);
        let page = map.project_box(p).page;
        if drop.visible {
            let style = painter.style((d.index, 3 + style_offset, [0; 4]), || {
                (Style::Line(drop.clone()), id)
            });
            let foot = [p[0], p[1], floor];
            let mid = [p[0], p[1], (p[2] + floor) / 2.0];
            let shape = Shape::Segment(page, map.project_box(foot).page);
            painter.push(map.sort_key(mid), style, shape);
        }
        let fill = z_color(plot, range, zi, LINE_LEVELS).unwrap_or(s.fill);
        let style = painter.style(
            (d.index, 2 + style_offset, [fill.r, fill.g, fill.b, fill.a]),
            || {
                let edge = if s.edge == s.fill { fill } else { s.edge };
                let symbol = crate::style::Symbol {
                    fill,
                    edge,
                    ..s.clone()
                };
                (Style::Symbol(symbol), id)
            },
        );
        painter.push(map.sort_key(p), style, Shape::Mark(page));
    }
}

/// Which sides of the box are at the back (the walls) for the current view.
struct BoxSides {
    /// Box X of the back side wall.
    x_far: f64,
    /// Box Y of the back side wall.
    y_far: f64,
    /// Box Z of the floor.
    floor: f64,
}

impl BoxSides {
    fn of(map: &ThreeDMap) -> Self {
        let [hx, hy, _] = map.half;
        let far = |a: [f64; 3], b: [f64; 3], h: f64| {
            if map.sort_key(a) >= map.sort_key(b) {
                h
            } else {
                -h
            }
        };
        Self {
            x_far: far([hx, 0.0, 0.0], [-hx, 0.0, 0.0], hx),
            y_far: far([0.0, hy, 0.0], [0.0, -hy, 0.0], hy),
            floor: map.floor_box_z(),
        }
    }

    /// The twelve edges of the box.
    fn edges(&self, map: &ThreeDMap) -> Vec<([f64; 3], [f64; 3])> {
        let c = map.box_corners();
        let mut out = Vec::with_capacity(12);
        for i in 0..8 {
            for bit in 0..3 {
                if i & (1 << bit) == 0 {
                    out.push((c[i], c[i | 1 << bit]));
                }
            }
        }
        out
    }

    /// `true` if the edge from `a` to `b` lies on a back wall or the floor.
    fn is_back_edge(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        let on = |k: usize, v: f64| (a[k] - v).abs() < 1e-12 && (b[k] - v).abs() < 1e-12;
        on(0, self.x_far) || on(1, self.y_far) || on(2, self.floor)
    }
}

/// Polygon through box points, closed.
fn box_polygon(map: &ThreeDMap, pts: &[[f64; 3]]) -> BezPath {
    let page: Vec<Point> = pts.iter().map(|p| map.project_box(*p).page).collect();
    let mut path = polyline(&page);
    path.close_path();
    path
}

/// Draws the back walls and the floor, the grid lines on them, and their edges.
fn draw_walls(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    map: &ThreeDMap,
    sides: &BoxSides,
    ta: &ThreeDAxes,
    axes: &[AxisInfo; 3],
    tp: &ObjectPath,
) {
    let [hx, hy, hz] = map.half;
    let (xf, yf, zf) = (sides.x_far, sides.y_far, sides.floor);
    let walls = [
        [[-hx, -hy, zf], [hx, -hy, zf], [hx, hy, zf], [-hx, hy, zf]],
        [[xf, -hy, -hz], [xf, hy, -hz], [xf, hy, hz], [xf, -hy, hz]],
        [[-hx, yf, -hz], [hx, yf, -hz], [hx, yf, hz], [-hx, yf, hz]],
    ];
    let mut outline = BezPath::new();
    for w in &walls {
        outline.extend(box_polygon(map, w).elements().iter().copied());
    }
    if ta.walls.visible {
        let id = b.id(&tp.child("walls"));
        // One path per wall, so the walls do not cancel where they meet.
        for w in &walls {
            push_fill(out, box_polygon(map, w), ta.walls.color, id);
        }
    }
    // Grid lines: for each axis value, on the two walls (or floor) the axis runs along.
    for (k, a) in axes.iter().enumerate() {
        let gp = tp.child(a.seg).child("grid");
        for (style, values, seg) in [
            (&a.axis.grid.minor, &a.ticks.minor, "minor"),
            (&a.axis.grid.major, &a.ticks.major, "major"),
        ] {
            let mut path = BezPath::new();
            let (lo, hi) = (a.range.0.min(a.range.1), a.range.0.max(a.range.1));
            let tol = (hi - lo) * 1e-9;
            for &v in values.iter().filter(|v| **v > lo + tol && **v < hi - tol) {
                let mut probe = [0.0; 3];
                probe[k] = v;
                let t = map.to_box(probe[0], probe[1], probe[2])[k];
                let lines: [([f64; 3], [f64; 3]); 2] = match k {
                    0 => [([t, -hy, zf], [t, hy, zf]), ([t, yf, -hz], [t, yf, hz])],
                    1 => [([-hx, t, zf], [hx, t, zf]), ([xf, t, -hz], [xf, t, hz])],
                    _ => [([xf, -hy, t], [xf, hy, t]), ([-hx, yf, t], [hx, yf, t])],
                };
                for (p, q) in lines {
                    path.move_to(map.project_box(p).page);
                    path.line_to(map.project_box(q).page);
                }
            }
            let id = b.id(&gp.child(seg));
            push_line(out, path, style, Cap::Butt, id);
        }
    }
    let id = b.id(&tp.child("frame"));
    push_line(out, outline, &ta.frame, Cap::Butt, id);
}

/// Draws the X, Y and Z axes along front edges of the box: lines, ticks, labels and titles.
#[allow(clippy::too_many_arguments)]
fn draw_axes(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    map: &ThreeDMap,
    sides: &BoxSides,
    ta: &ThreeDAxes,
    axes: &[AxisInfo; 3],
    titles: &[String; 3],
    tp: &ObjectPath,
) {
    let [hx, hy, hz] = map.half;
    let (x_near, y_near, zf) = (-sides.x_far, -sides.y_far, sides.floor);
    // The vertical edge for Z: the leftmost on the page; of two, the one farther back.
    let corners = [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)];
    let (zx, zy) = corners
        .iter()
        .copied()
        .min_by(|a, c| {
            let pa = map.project_box([a.0, a.1, 0.0]);
            let pc = map.project_box([c.0, c.1, 0.0]);
            let dx = pa.page.x - pc.page.x;
            if dx.abs() > 0.5 {
                dx.total_cmp(&0.0)
            } else {
                map.sort_key([c.0, c.1, 0.0])
                    .total_cmp(&map.sort_key([a.0, a.1, 0.0]))
            }
        })
        .unwrap_or((-hx, -hy));
    // Each axis: start and end of its edge (box), and the outward direction (box).
    let edges = [
        (
            [-hx, y_near, zf],
            [hx, y_near, zf],
            [0.0, y_near.signum(), 0.0],
        ),
        (
            [x_near, -hy, zf],
            [x_near, hy, zf],
            [x_near.signum(), 0.0, 0.0],
        ),
        (
            [zx, zy, -hz],
            [zx, zy, hz],
            normalize([zx.signum(), zy.signum(), 0.0]),
        ),
    ];
    let tick = ta.tick_length.max(0.0);
    let gap = tick + ta.label_offset.max(0.0);
    // Labels drawn so far: where two axes meet at a corner, a later label that would cover
    // an earlier one is left out.
    let mut placed: Vec<Rect> = Vec::new();
    for (k, (a, (start, end, out_dir))) in axes.iter().zip(edges).enumerate() {
        let ap = tp.child(a.seg);
        let mid: [f64; 3] = std::array::from_fn(|q| (start[q] + end[q]) / 2.0);
        let dir = map.page_direction(mid, out_dir);
        let at = |v: f64| {
            let mut p = start;
            let mut probe = [0.0; 3];
            probe[k] = v;
            p[k] = map.to_box(probe[0], probe[1], probe[2])[k];
            map.project_box(p).page
        };
        let mut path = polyline(&[map.project_box(start).page, map.project_box(end).page]);
        let (lo, hi) = (a.range.0.min(a.range.1), a.range.0.max(a.range.1));
        let tol = (hi - lo) * 1e-9;
        if tick > 0.0 {
            for (values, len) in [(&a.ticks.major, tick), (&a.ticks.minor, tick / 2.0)] {
                for &v in values.iter().filter(|v| **v >= lo - tol && **v <= hi + tol) {
                    let p = at(v);
                    path.move_to(p);
                    path.line_to(p + dir * len);
                }
            }
        }
        let id = b.id(&ap.child("line"));
        push_line(out, path, &a.axis.line, Cap::Butt, id);

        let id = b.id(&ap);
        let anchor = anchor_towards(dir);
        let mut extent = 0.0f64;
        if a.axis.labels_visible {
            let style = text_style(&a.axis.font);
            let mut own = Vec::new();
            for (v, text) in &a.labels {
                let m = measure(text, &style);
                extent = extent.max(dir.x.abs() * m.width + dir.y.abs() * m.height);
                let mut prims = Vec::new();
                let r = draw_text(
                    &mut prims,
                    at(*v) + dir * gap,
                    anchor,
                    text,
                    &a.axis.font,
                    0.0,
                    id,
                );
                let shrunk = r.inflate(-0.5, -0.5);
                if !placed.iter().any(|p| p.intersect(shrunk).area() > 0.0) {
                    out.append(&mut prims);
                    own.push(r);
                }
            }
            placed.extend(own);
        }
        let pos = map.project_box(mid).page + dir * (gap + extent + 3.0);
        draw_text(out, pos, anchor, &titles[k], &a.axis.title_font, 0.0, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(azimuth: f64, elevation: f64) -> ThreeDMap {
        let axes = ThreeDAxes {
            azimuth,
            elevation,
            ..ThreeDAxes::default()
        };
        ThreeDMap::new(
            &axes,
            [(0.0, 1.0), (0.0, 1.0), (0.0, 1.0)],
            Rect::new(0.0, 0.0, 200.0, 200.0),
        )
    }

    #[test]
    fn axis_ranges_snap_to_ticks() {
        let a = ThreeDAxis::default();
        assert_eq!(axis_range(&a, Some((0.3, 9.2))), (0.0, 10.0));
        assert_eq!(axis_range(&a, Some((-2.0, 2.0))), (-2.0, 2.0));
        let fixed = ThreeDAxis {
            min: Some(1.0),
            ..ThreeDAxis::default()
        };
        assert_eq!(axis_range(&fixed, Some((0.3, 9.2))), (1.0, 10.0));
        assert_eq!(axis_range(&a, None), (0.0, 1.0));
    }

    #[test]
    fn back_sides_face_away_from_the_viewer() {
        // Azimuth 35°: looking along +Y and a little along −X, so +Y and −X are at the back.
        let s = BoxSides::of(&map(35.0, 25.0));
        assert_eq!((s.x_far, s.y_far, s.floor), (-1.0, 1.0, -0.75));
        let s = BoxSides::of(&map(-145.0, -20.0));
        assert_eq!((s.x_far, s.y_far, s.floor), (1.0, -1.0, 0.75));
    }

    #[test]
    fn floor_picking_inverts_the_projection() {
        for persp in [false, true] {
            let axes = ThreeDAxes {
                perspective: persp,
                azimuth: 30.0,
                elevation: 40.0,
                ..ThreeDAxes::default()
            };
            let m = ThreeDMap::new(
                &axes,
                [(0.0, 10.0), (-5.0, 5.0), (0.0, 1.0)],
                Rect::new(0.0, 0.0, 300.0, 200.0),
            );
            let p = m.to_page(7.0, -2.0, m.floor_z());
            let (x, y) = m.to_floor(p);
            assert!((x - 7.0).abs() < 1e-9 && (y + 2.0).abs() < 1e-9, "{x} {y}");
        }
    }
}
