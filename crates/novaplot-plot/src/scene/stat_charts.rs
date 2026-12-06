//! Pareto charts, Bland–Altman plots, forest plots, raincloud plots, marginal panels of
//! scatter plots and 2D kernel density plots (see [`crate::stat_charts`]).
//!
//! [`prepare`] computes the geometry of the charts in data units before the axis ranges are
//! known; [`draw`] draws a chart into the clipped plot area and [`draw_outside`] what lies
//! outside it (the percent scale of a Pareto chart, marginal panels).

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape};
use novaplot_render::{ObjectId, Primitive};
use novaplot_text::Anchor;

use super::axes::{AxisMap, PlotData, format_sig};
use super::contour::{FieldData, Grid, GridError};
use super::plots::draw_symbols;
use super::stat::{Group, StatGeom};
use super::{Builder, DataSource, draw_text, polyline, push_fill, push_line};
use crate::graph::{Plot, PlotKind};
use crate::stat_charts::{BlandAltman, MarginalKind, kde2d, pareto};
use crate::stat_style::BandwidthRule;
use crate::stats;
use crate::style::{LineStyle, Symbol, SymbolShape};

/// Gap between the plot area and a marginal panel in points.
const MARGIN_GAP: f64 = 4.0;
/// Points of a marginal density curve.
const DENSITY_POINTS: usize = 120;
/// Half height of a forest plot's summary diamond in rows.
const DIAMOND_HALF: f64 = 0.3;

/// What a chart draws, in data units.
#[derive(Debug, Clone)]
pub(super) enum ChartGeom {
    /// Pareto bars (category position, value), the cumulative percentage after each bar, the
    /// total of all bars and the half bar width in category units.
    Pareto {
        bars: Vec<(f64, f64)>,
        cumulative: Vec<f64>,
        total: f64,
        half: f64,
    },
    /// A Bland–Altman comparison and the distance of its limits in standard deviations.
    BlandAltman { ba: BlandAltman, z: f64 },
    /// Forest rows (top to bottom) and the value of no effect.
    Forest { rows: Vec<ForestRow>, null: f64 },
    /// Raincloud groups; `horizontal`: groups along Y, values along X.
    Rain {
        groups: Vec<Group>,
        horizontal: bool,
    },
}

/// One row of a forest plot.
#[derive(Debug, Clone)]
pub(super) struct ForestRow {
    /// Y position: rows stand at n, n − 1, … 1 from the top.
    pub y: f64,
    /// Name written on the Y axis.
    pub name: String,
    /// Estimate and the interval around it (NaN = missing).
    pub estimate: f64,
    pub lower: f64,
    pub upper: f64,
    /// Side of the square in points.
    pub size: f64,
    /// The pooled summary, drawn as a diamond.
    pub summary: bool,
}

/// The texts of the X column of `p` (its category or study names), if it is a text column.
fn x_texts(source: &dyn DataSource, p: &Plot) -> Option<std::sync::Arc<[String]>> {
    (!p.x_column.is_empty())
        .then(|| source.texts(p.x_sheet(), &p.x_column))
        .flatten()
}

/// Computes the geometry of the charts in `data`. Pareto charts put their categories on the
/// X axis (`categories`), forest plots their study names and horizontal rainclouds their
/// groups on the Y axis (`y_categories`). Must run after [`super::stat::prepare`], whose
/// groups the rainclouds take over.
pub(super) fn prepare(
    source: &dyn DataSource,
    data: &mut [PlotData],
    categories: &mut Option<Vec<String>>,
    y_categories: &mut Option<Vec<String>>,
) {
    // Rainclouds lie on their side only if every grouped plot of the layer is a horizontal
    // raincloud (the groups then move from the X to the Y axis).
    let grouped: Vec<&PlotData> = data.iter().filter(|d| d.plot.kind.is_grouped()).collect();
    let horizontal = !grouped.is_empty()
        && grouped
            .iter()
            .all(|d| d.plot.kind == PlotKind::Raincloud && d.plot.chart.horizontal);
    if horizontal && y_categories.is_none() {
        *y_categories = categories.take();
    }
    for d in data.iter_mut() {
        let p = d.plot;
        match p.kind {
            PlotKind::Raincloud => {
                if let Some(StatGeom::Groups(groups)) = d.stat.take() {
                    d.chart = Some(ChartGeom::Rain { groups, horizontal });
                }
            }
            PlotKind::Pareto => {
                let names: Vec<String> = match x_texts(source, p) {
                    Some(t) => t.to_vec(),
                    None => d.x.iter().map(|v| format_sig(*v, 6)).collect(),
                };
                let par = pareto(&names, &d.y, p.chart.sort_descending);
                let cats = categories.get_or_insert_with(Vec::new);
                let bars = par
                    .names
                    .iter()
                    .zip(&par.values)
                    .map(|(n, v)| {
                        let k = cats.iter().position(|c| c == n).unwrap_or_else(|| {
                            cats.push(n.clone());
                            cats.len() - 1
                        });
                        ((k + 1) as f64, *v)
                    })
                    .collect();
                d.chart = Some(ChartGeom::Pareto {
                    bars,
                    total: par.total(),
                    cumulative: par.cumulative_percent,
                    half: p.column_width.clamp(1.0, 100.0) / 200.0,
                });
            }
            PlotKind::BlandAltman => {
                let len = d.len;
                if let Some(ba) = crate::stat_charts::bland_altman(
                    &d.x[..len],
                    &d.y[..len],
                    p.chart.percent_difference,
                ) {
                    d.chart = Some(ChartGeom::BlandAltman {
                        ba,
                        z: p.chart.agreement_z.max(0.0),
                    });
                }
            }
            PlotKind::Forest => {
                let rows = forest_rows(source, d);
                if y_categories.is_none() {
                    let mut names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
                    names.reverse();
                    *y_categories = Some(names);
                }
                let null = if p.chart.ratio { 1.0 } else { 0.0 };
                d.chart = Some(ChartGeom::Forest { rows, null });
            }
            _ => {}
        }
    }
}

/// The rows of a forest plot, top to bottom.
fn forest_rows(source: &dyn DataSource, d: &PlotData) -> Vec<ForestRow> {
    let p = d.plot;
    let column = |c: &str| {
        (!c.is_empty())
            .then(|| source.values(&p.source, c))
            .flatten()
    };
    let at = |v: &Option<std::sync::Arc<[f64]>>, i: usize| {
        v.as_ref()
            .and_then(|v| v.get(i).copied())
            .unwrap_or(f64::NAN)
    };
    let (lower, upper) = (column(&p.low_column), column(&p.high_column));
    let weights = column(&p.modifiers.size_column);
    let w_range = weights
        .as_ref()
        .and_then(|w| crate::graph::Modifiers::size_range(w));
    let texts = x_texts(source, p);
    let mut rows: Vec<ForestRow> = (0..d.y.len())
        .filter_map(|i| {
            let estimate = d.y[i];
            let name = match &texts {
                Some(t) => t.get(i).map(|s| s.trim().to_owned()).unwrap_or_default(),
                None => format!("{}", i + 1),
            };
            if !estimate.is_finite() && name.is_empty() {
                return None;
            }
            let size = match (w_range, weights.is_some()) {
                (Some(r), true) => p.modifiers.size_of(at(&weights, i), r).unwrap_or(0.0),
                _ => p.symbol.size.max(4.0),
            };
            Some(ForestRow {
                y: 0.0,
                name,
                estimate,
                lower: at(&lower, i),
                upper: at(&upper, i),
                size,
                summary: false,
            })
        })
        .collect();
    let n = rows.len();
    for (k, r) in rows.iter_mut().enumerate() {
        r.y = (n - k) as f64;
        r.summary = p.chart.summary_row && k + 1 == n;
    }
    rows
}

/// `true` if a forest plot of `data` asks for a logarithmic X axis (ratio measures).
pub(super) fn wants_log_x(data: &[PlotData]) -> bool {
    data.iter()
        .any(|d| d.plot.kind == PlotKind::Forest && d.plot.chart.ratio)
}

impl ChartGeom {
    /// Points the axis ranges must include, in data units.
    pub(super) fn extent_points(&self) -> Vec<(f64, f64)> {
        match self {
            ChartGeom::Pareto {
                bars, total, half, ..
            } => {
                let mut pts: Vec<(f64, f64)> = bars
                    .iter()
                    .flat_map(|(c, v)| [(c - half, *v), (c + half, 0.0)])
                    .collect();
                if let Some((c, _)) = bars.first() {
                    pts.push((*c, *total));
                }
                pts
            }
            ChartGeom::BlandAltman { ba, z } => {
                let mut pts = ba.points.clone();
                let (lo, hi) = ba.limits(*z);
                let x0 = pts[0].0;
                pts.extend([(x0, lo), (x0, hi)]);
                pts
            }
            ChartGeom::Forest { rows, null } => {
                let mut pts = vec![(*null, 0.5), (*null, rows.len() as f64 + 0.5)];
                for r in rows {
                    for v in [r.estimate, r.lower, r.upper] {
                        if v.is_finite() {
                            pts.push((v, r.y));
                        }
                    }
                }
                pts
            }
            ChartGeom::Rain { groups, horizontal } => groups
                .iter()
                .flat_map(|g| {
                    let mut pts: Vec<(f64, f64)> = Vec::new();
                    let (a, b) = (g.center - g.half, g.center + g.half);
                    if let (Some(lo), Some(hi)) = (g.values.first(), g.values.last()) {
                        pts.extend([(a, *lo), (b, *hi)]);
                    }
                    if let (Some(lo), Some(hi)) = (g.density.first(), g.density.last()) {
                        pts.extend([(a, lo.0), (b, hi.0)]);
                    }
                    if *horizontal {
                        pts.iter_mut().for_each(|p| *p = (p.1, p.0));
                    }
                    pts
                })
                .collect(),
        }
    }

    /// `true` if the Y range should include zero (bars start there).
    pub(super) fn starts_at_zero(&self) -> bool {
        matches!(self, ChartGeom::Pareto { .. })
    }
}

/// `true` if a Pareto chart of `data` draws its cumulative-percent scale at the right edge, so
/// the layer's right axis shows no ticks or labels of its own there.
pub(super) fn owns_right_scale(data: &[PlotData]) -> bool {
    data.iter()
        .any(|d| matches!(d.chart, Some(ChartGeom::Pareto { .. })))
}

/// The density of a 2D KDE plot on its grid (see [`crate::stat_charts::Kde2d`]), as the field
/// of a filled contour plot.
pub(super) fn kde_field(plot: &Plot, xs: &[f64], ys: &[f64]) -> FieldData {
    let n = plot.chart.kde_grid.clamp(5, 400) as usize;
    let grid = match kde2d(xs, ys, plot.chart.kde_factor, n) {
        Some((xs, ys, z)) => Ok(Grid { xs, ys, z }),
        None => Err(GridError::TooFew),
    };
    let z_range = grid.as_ref().ok().and_then(Grid::z_range);
    let color_range = grid
        .as_ref()
        .ok()
        .and_then(|g| plot.modifiers.color_range(&g.z));
    let levels = z_range
        .map(|r| plot.contour.level_values(r))
        .unwrap_or_default();
    FieldData {
        grid,
        color_range,
        levels,
        image: None,
    }
}

/// Draws the chart of `d` into `out` (the clipped plot area); `pp` is the plot's path.
pub(super) fn draw(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    d: &PlotData,
    geom: &ChartGeom,
    (x, y): (&AxisMap, &AxisMap),
    pp: &ObjectPath,
) {
    let plot = d.plot;
    let ch = &plot.chart;
    let id = b.id(pp);
    let pt = |a: f64, v: f64| Point::new(x.to_pt(a), y.to_pt(v));
    match geom {
        ChartGeom::Pareto {
            bars,
            cumulative,
            total,
            half,
        } => {
            let mut path = BezPath::new();
            for (c, v) in bars {
                let r = Rect::from_points(pt(c - half, 0.0), pt(c + half, *v));
                if r.is_finite() && *v > 0.0 {
                    path.extend(r.path_elements(0.1));
                }
            }
            if plot.fill.visible {
                push_fill(out, path.clone(), plot.fill.color, id);
            }
            push_line(out, path, &plot.line, Cap::Butt, id);
            let pts: Vec<Point> = bars
                .iter()
                .zip(cumulative)
                .map(|((c, _), p)| pt(*c, total * p / 100.0))
                .filter(|p| p.is_finite())
                .collect();
            let lid = b.id(&pp.child("chart").child("cumulative_line"));
            let line = &ch.cumulative_line;
            push_line(out, polyline(&pts), line, Cap::Round, lid);
            if line.visible {
                let dot = Symbol {
                    shape: SymbolShape::Circle,
                    size: (line.width * 3.0).max(4.0),
                    fill: line.color,
                    edge: line.color,
                    edge_width: 0.0,
                    visible: true,
                };
                draw_symbols(out, pts.into_iter(), &dot, lid);
            }
        }
        ChartGeom::BlandAltman { ba, z } => {
            let (lo, hi) = ba.limits(*z);
            let label_id = b.id(&pp.child("chart").child("label_font"));
            let lines = [
                (
                    ba.mean_difference,
                    &ch.mean_line,
                    "mean_line",
                    "Mean".to_owned(),
                ),
                (
                    hi,
                    &ch.agreement_line,
                    "agreement_line",
                    format!("+{} SD", format_sig(*z, 3)),
                ),
                (
                    lo,
                    &ch.agreement_line,
                    "agreement_line",
                    format!("−{} SD", format_sig(*z, 3)),
                ),
            ];
            for (v, style, seg, label) in lines {
                let lid = b.id(&pp.child("chart").child(seg));
                let (a, e) = (pt(x.lo, v), pt(x.hi, v));
                if !(a.is_finite() && e.is_finite()) {
                    continue;
                }
                push_line(out, polyline(&[a, e]), style, Cap::Butt, lid);
                if ch.line_labels {
                    let right = Point::new(a.x.max(e.x) - 3.0, a.y - 2.0);
                    let text = format!("{label} {}", format_sig(v, 3));
                    draw_text(
                        out,
                        right,
                        Anchor::BottomRight,
                        &text,
                        &ch.label_font,
                        0.0,
                        label_id,
                    );
                }
            }
            let marks = ba.points.iter().map(|(m, df)| pt(*m, *df));
            draw_symbols(out, marks.filter(|p| p.is_finite()), &plot.symbol, id);
        }
        ChartGeom::Forest { rows, null } => {
            let nid = b.id(&pp.child("chart").child("null_line"));
            let (a, e) = (pt(*null, y.lo), pt(*null, y.hi));
            if a.is_finite() && e.is_finite() {
                push_line(out, polyline(&[a, e]), &ch.null_line, Cap::Butt, nid);
            }
            let mut whiskers = BezPath::new();
            let mut squares = BezPath::new();
            let mut diamonds = BezPath::new();
            for r in rows {
                if r.summary {
                    let corners = [
                        pt(r.lower, r.y),
                        pt(r.estimate, r.y + DIAMOND_HALF),
                        pt(r.upper, r.y),
                        pt(r.estimate, r.y - DIAMOND_HALF),
                    ];
                    if corners.iter().all(|p| p.is_finite()) {
                        let mut dmd = polyline(&corners);
                        dmd.close_path();
                        diamonds.extend(dmd);
                    }
                    continue;
                }
                let (l, u) = (pt(r.lower, r.y), pt(r.upper, r.y));
                if l.is_finite() && u.is_finite() {
                    whiskers.move_to(l);
                    whiskers.line_to(u);
                }
                let c = pt(r.estimate, r.y);
                if c.is_finite() && r.size > 0.0 {
                    squares.extend(Rect::from_center_size(c, (r.size, r.size)).path_elements(0.1));
                }
            }
            push_line(out, whiskers, &plot.line, Cap::Butt, id);
            push_fill(out, squares, plot.line.color, id);
            if plot.fill.visible {
                push_fill(out, diamonds.clone(), plot.fill.color, id);
            }
            push_line(out, diamonds, &plot.line, Cap::Butt, id);
        }
        ChartGeom::Rain { groups, horizontal } => {
            for (gi, g) in groups.iter().enumerate() {
                draw_raincloud(out, d, g, gi, *horizontal, (x, y), id);
            }
        }
    }
}

/// One raincloud: the half violin on the right of (or above) the group's centre, a narrow box
/// just left of (below) it and the jittered points further out.
fn draw_raincloud(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    g: &Group,
    gi: usize,
    horizontal: bool,
    (x, y): (&AxisMap, &AxisMap),
    id: ObjectId,
) {
    let plot = d.plot;
    // Page point of (position along the group axis, value).
    let pt = |along: f64, v: f64| {
        if horizontal {
            Point::new(x.to_pt(v), y.to_pt(along))
        } else {
            Point::new(x.to_pt(along), y.to_pt(v))
        }
    };
    let (c, h) = (g.center, g.half);
    // Horizontal clouds rise above their line (towards higher Y positions).
    if !g.density.is_empty() {
        let mut pts: Vec<Point> = g.density.iter().map(|(v, w)| pt(c + h * w, *v)).collect();
        pts.extend(g.density.iter().rev().map(|(v, _)| pt(c, *v)));
        pts.retain(|p| p.is_finite());
        let mut path = polyline(&pts);
        path.close_path();
        if plot.fill.visible {
            push_fill(out, path.clone(), plot.fill.color, id);
        }
        push_line(out, path, &plot.line, Cap::Butt, id);
    }
    if let Some(s) = &g.summary {
        let (b0, b1) = (c - 0.16 * h, c - 0.04 * h);
        let body = Rect::from_points(pt(b0, s.q1), pt(b1, s.q3));
        if body.is_finite() {
            if plot.fill.visible {
                push_fill(out, body.to_path(0.1), plot.fill.color, id);
            }
            push_line(out, body.to_path(0.1), &plot.line, Cap::Butt, id);
        }
        let mid = (b0 + b1) / 2.0;
        let mut lines = BezPath::new();
        for (from, to) in [(s.q1, s.whisker_lo), (s.q3, s.whisker_hi)] {
            let (a, e) = (pt(mid, from), pt(mid, to));
            if a.is_finite() && e.is_finite() {
                lines.move_to(a);
                lines.line_to(e);
            }
        }
        push_line(out, lines, &plot.line, Cap::Butt, id);
        let (a, e) = (pt(b0, s.median), pt(b1, s.median));
        if a.is_finite() && e.is_finite() {
            push_line(out, polyline(&[a, e]), &plot.stat.overlay, Cap::Butt, id);
        }
    }
    // The rain: jittered points between 0.3 and 0.9 half widths on the other side.
    let st = &plot.stat;
    let spread = 0.6 * h * st.jitter.clamp(0.0, 100.0) / 100.0;
    let seed = (st.seed as u64) ^ ((gi as u64) << 32);
    let pts = g.values.iter().enumerate().map(|(i, v)| {
        let j = stats::jitter(seed, i as u64);
        pt(c - 0.6 * h + j * spread, *v)
    });
    draw_symbols(out, pts.filter(|p| p.is_finite()), &plot.symbol, id);
}

/// The scatter plot of `data` that has marginal panels, if any (the first).
fn marginal_plot<'a, 'b>(data: &'a [PlotData<'b>]) -> Option<&'a PlotData<'b>> {
    data.iter().find(|d| {
        matches!(d.plot.kind, PlotKind::Scatter | PlotKind::LineSymbol)
            && d.plot.chart.marginal != MarginalKind::None
    })
}

/// Shrinks the plot area `rect` to make room for marginal panels along its top and right
/// edges, if a plot of `data` has them. Returns the room the right panel takes beyond the
/// area's right edge (0 without panels), where colour bars must not go.
pub(super) fn reserve_marginal(data: &[PlotData], rect: &mut Rect) -> f64 {
    let Some(d) = marginal_plot(data) else {
        return 0.0;
    };
    let room = d.plot.chart.marginal_size.clamp(10.0, 200.0) + MARGIN_GAP;
    let (w, h) = (rect.width(), rect.height());
    rect.y0 += room.min(h * 0.5);
    rect.x1 -= room.min(w * 0.5);
    room
}

/// Equal-width histogram of the finite `values` with `bins` bins over their range (a single
/// value is widened to ± 0.5): bin edges and counts (numpy's rules, see
/// [`stats::bin_counts`]).
pub(super) fn marginal_hist(values: &[f64], bins: usize) -> (Vec<f64>, Vec<f64>) {
    let sorted = stats::sorted_finite(values);
    let (Some(&lo), Some(&hi)) = (sorted.first(), sorted.last()) else {
        return (Vec::new(), Vec::new());
    };
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        (lo - 0.5, hi + 0.5)
    };
    let n = bins.max(1);
    let edges: Vec<f64> = (0..=n)
        .map(|k| {
            if k == n {
                hi
            } else {
                lo + (hi - lo) * k as f64 / n as f64
            }
        })
        .collect();
    let counts = stats::bin_counts(&sorted, &edges);
    (edges, counts)
}

/// Draws what the charts of `data` put outside the plot area `rect`: the percent scale of a
/// Pareto chart at the right edge and the marginal panels of a scatter plot. `lp` is the
/// layer's path.
pub(super) fn draw_outside(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    data: &[PlotData],
    rect: Rect,
    (x, y): (&AxisMap, &AxisMap),
    lp: &ObjectPath,
) {
    for d in data {
        if let Some(ChartGeom::Pareto { total, .. }) = &d.chart {
            let pp = lp.child(format!("plot:{}", d.index)).child("chart");
            let id = b.id(&pp.child("label_font"));
            let line = &d.plot.chart.cumulative_line;
            let mut ticks = BezPath::new();
            for k in 0..=5 {
                let p = 20.0 * k as f64;
                let py = y.to_pt(total * p / 100.0);
                if !py.is_finite() || py < rect.y0 - 0.5 || py > rect.y1 + 0.5 {
                    continue;
                }
                ticks.move_to((rect.x1, py));
                ticks.line_to((rect.x1 + 4.0, py));
                let pos = Point::new(rect.x1 + 6.0, py);
                draw_text(
                    out,
                    pos,
                    Anchor::Left,
                    &format!("{p} %"),
                    &d.plot.chart.label_font,
                    0.0,
                    id,
                );
            }
            let style = LineStyle::solid(line.color, 0.75);
            push_line(out, ticks, &style, Cap::Butt, id);
        }
    }
    let Some(d) = marginal_plot(data) else {
        return;
    };
    let plot = d.plot;
    let ch = &plot.chart;
    let id = b.id(&lp.child(format!("plot:{}", d.index)).child("chart"));
    let size = ch.marginal_size.clamp(10.0, 200.0);
    let fill = plot.symbol.fill.with_alpha(110);
    let edge = LineStyle::solid(plot.symbol.edge, 0.75);
    let bins = usize::try_from(ch.marginal_bins).unwrap_or(1).clamp(1, 500);
    let (xs, ys) = (&d.x[..d.len], &d.y[..d.len]);
    // Each panel: (values, mapping, whether it is the top panel).
    for (values, map, top) in [(xs, x, true), (ys, y, false)] {
        // Page position across the panel (`t`, 0 … 1 of the panel height) at `along` (page
        // coordinate along the plot area's edge).
        let place = |along: f64, t: f64| {
            if top {
                Point::new(along, rect.y0 - MARGIN_GAP - t * size)
            } else {
                Point::new(rect.x1 + MARGIN_GAP + t * size, along)
            }
        };
        let (lo_pt, hi_pt) = if top {
            (rect.x0, rect.x1)
        } else {
            (rect.y0, rect.y1)
        };
        let clamp = |v: f64| v.clamp(lo_pt.min(hi_pt), lo_pt.max(hi_pt));
        let mut shape = BezPath::new();
        if ch.marginal == MarginalKind::Histogram {
            let (edges, counts) = marginal_hist(values, bins);
            let peak = counts.iter().copied().fold(0.0, f64::max);
            for (e, c) in edges.windows(2).zip(&counts) {
                let (a, z) = (map.to_pt(e[0]), map.to_pt(e[1]));
                if *c <= 0.0 || !(a.is_finite() && z.is_finite()) || peak <= 0.0 {
                    continue;
                }
                let t = c / peak;
                let r = Rect::from_points(place(clamp(a), 0.0), place(clamp(z), t));
                shape.extend(r.path_elements(0.1));
            }
        } else {
            let sorted = stats::sorted_finite(values);
            let h = stats::kde_bandwidth(&sorted, BandwidthRule::Scott, 1.0);
            if !(h > 0.0 && h.is_finite()) {
                continue;
            }
            let curve: Vec<(f64, f64)> = (0..=DENSITY_POINTS)
                .map(|i| {
                    let v = map.lo + (map.hi - map.lo) * i as f64 / DENSITY_POINTS as f64;
                    (map.to_pt(v), stats::kde(&sorted, h, v))
                })
                .filter(|(p, dn)| p.is_finite() && dn.is_finite())
                .collect();
            let peak = curve.iter().map(|c| c.1).fold(0.0, f64::max);
            if curve.len() < 2 || peak <= 0.0 {
                continue;
            }
            let mut pts: Vec<Point> = curve.iter().map(|(p, dn)| place(*p, dn / peak)).collect();
            pts.push(place(curve[curve.len() - 1].0, 0.0));
            pts.push(place(curve[0].0, 0.0));
            shape = polyline(&pts);
            shape.close_path();
        }
        push_fill(out, shape.clone(), fill, id);
        push_line(out, shape, &edge, Cap::Butt, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values 0 … 9 and a 10 in 5 bins over 0 … 10: [0, 2), [2, 4), … [8, 10] hold 2, 2, 2,
    /// 2, 3 values (numpy.histogram(v, 5)).
    #[test]
    fn marginal_bins() {
        let mut v: Vec<f64> = (0..=10).map(f64::from).collect();
        v.push(f64::NAN);
        let (edges, counts) = marginal_hist(&v, 5);
        assert_eq!(edges, [0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        assert_eq!(counts, [2.0, 2.0, 2.0, 2.0, 3.0]);
        let (edges, counts) = marginal_hist(&[3.0], 2);
        assert_eq!((edges, counts), (vec![2.5, 3.0, 3.5], vec![0.0, 1.0]));
    }
}
