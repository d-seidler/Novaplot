//! Statistical plots: histogram, box, violin, strip, QQ and ECDF.
//!
//! [`prepare`] summarises the Y values of each statistical plot into a [`StatGeom`] in data
//! units (before the axis ranges are known, so the ranges can include it); [`draw`] maps
//! and draws it.

use std::collections::HashMap;

use novaplot_render::ObjectId;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape};

use super::axes::{AxisMap, PlotData};
use super::plots::draw_symbols;
use super::{polyline, push_fill, push_line};
use crate::graph::PlotKind;
use crate::stat_style::{HistCurve, HistNorm, StatStyle, ViolinInner, WhiskerRule};
use crate::stats::{self, BoxStats};
use crate::style::{Dash, SymbolShape};

/// Points of a density or distribution curve.
const CURVE_POINTS: usize = 200;
/// Points of the outline of one violin side.
const VIOLIN_POINTS: usize = 100;
/// Violins without cut run this many bandwidths beyond the data (as seaborn).
const VIOLIN_CUT: f64 = 2.0;

/// What a statistical plot draws, in data units.
#[derive(Debug, Clone)]
pub(super) enum StatGeom {
    /// Histogram bars between `edges` with `heights`, and an optional curve.
    Hist {
        edges: Vec<f64>,
        heights: Vec<f64>,
        curve: Vec<(f64, f64)>,
    },
    /// Box, violin or strip groups.
    Groups(Vec<Group>),
    /// QQ points (theoretical quantile, value) and the reference line (slope, intercept).
    Qq {
        pts: Vec<(f64, f64)>,
        line: Option<(f64, f64)>,
    },
    /// Sorted values of an ECDF.
    Ecdf { xs: Vec<f64> },
    /// Ridges of a ridgeline plot, top to bottom.
    Ridges(Vec<Ridge>),
}

/// One ridge of a ridgeline plot.
#[derive(Debug, Clone)]
pub(super) struct Ridge {
    /// Y position of the baseline: ridges stand at 1, 2, … from the bottom, the first at the top.
    pub base: f64,
    /// Name of the group, written on the Y axis.
    pub name: String,
    /// Outline: (value, height above the baseline in Y units).
    pub density: Vec<(f64, f64)>,
}

/// One box, violin or strip.
#[derive(Debug, Clone)]
pub(super) struct Group {
    /// Centre on the X axis.
    pub center: f64,
    /// Half of the drawn width in X data units.
    pub half: f64,
    /// Sorted finite values.
    pub values: Vec<f64>,
    /// Box plot summary (`None` without values).
    pub summary: Option<BoxStats>,
    /// Violin outline: (value, density scaled to 0…1).
    pub density: Vec<(f64, f64)>,
}

/// Places the groups of box, violin and strip plots and computes the geometry of every
/// statistical plot.
///
/// Without a category axis each distinct Y column (book and column) of the grouped plots gets
/// a category 1, 2, … named after the plot, so several columns stand side by side and a box
/// and a strip of the same column overlap. With a category axis (a text X column), each plot
/// is split by category and the plots of one category stand side by side, like grouped
/// columns, `gap` (fraction of the category width) apart.
pub(super) fn prepare(
    source: &dyn super::DataSource,
    data: &mut [PlotData],
    categories: &mut Option<Vec<String>>,
    gap: f64,
) {
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for d in data.iter().filter(|d| d.plot.kind.is_grouped()) {
        let key = (d.plot.source.clone(), d.plot.y_column.clone());
        if !keys.contains(&key) {
            keys.push(key);
            names.push(d.plot.display_name(source));
        }
    }
    let by_category = categories.is_some();
    if !keys.is_empty() && !by_category {
        *categories = Some(names);
    }
    let n = keys.len().max(1);
    prepare_ridges(source, data);
    for d in data.iter_mut() {
        let kind = d.plot.kind;
        if !kind.is_statistical() || kind == PlotKind::Ridgeline {
            continue;
        }
        let st = &d.plot.stat;
        let ys = &d.y[..d.y.len()];
        d.stat = Some(if kind.is_grouped() {
            let k = keys
                .iter()
                .position(|(s, c)| *s == d.plot.source && *c == d.plot.y_column)
                .unwrap_or(0);
            let width = st.box_width.clamp(1.0, 100.0) / 100.0;
            let mut groups: Vec<(f64, f64, Vec<f64>)> = Vec::new();
            if by_category && d.x_category {
                // One group per category, dodged among the grouped plots.
                let slot = (1.0 - gap).clamp(0.05, 1.0) / n as f64;
                let mut index: HashMap<u64, usize> = HashMap::new();
                for (&c, &v) in d.x.iter().zip(ys).take(d.len) {
                    if !c.is_finite() || !v.is_finite() {
                        continue;
                    }
                    let center = c - slot * n as f64 / 2.0 + slot * (k as f64 + 0.5);
                    let g = *index.entry(c.to_bits()).or_insert_with(|| {
                        groups.push((center, slot * width / 2.0, Vec::new()));
                        groups.len() - 1
                    });
                    groups[g].2.push(v);
                }
            } else {
                groups.push(((k + 1) as f64, width / 2.0, ys.to_vec()));
            }
            StatGeom::Groups(
                groups
                    .into_iter()
                    .map(|(center, half, v)| group(kind, st, center, half, &v))
                    .collect(),
            )
        } else {
            let sorted = stats::sorted_finite(ys);
            match kind {
                PlotKind::Histogram => histogram(st, &sorted),
                PlotKind::Qq => StatGeom::Qq {
                    pts: stats::qq_points(&sorted),
                    line: st.reference_line.then(|| stats::qq_line(&sorted)).flatten(),
                },
                _ => StatGeom::Ecdf { xs: sorted },
            }
        });
    }
}

fn group(kind: PlotKind, st: &StatStyle, center: f64, half: f64, values: &[f64]) -> Group {
    let values = stats::sorted_finite(values);
    let rule = if kind == PlotKind::Box {
        st.whiskers
    } else {
        WhiskerRule::Tukey
    };
    let summary = stats::box_stats(&values, rule);
    let mut density = Vec::new();
    if matches!(kind, PlotKind::Violin | PlotKind::Raincloud) {
        density = density_outline(st, &values);
        let peak = density.iter().map(|p| p.1).fold(0.0, f64::max);
        if peak > 0.0 {
            for p in &mut density {
                p.1 /= peak;
            }
        }
    }
    Group {
        center,
        half,
        values,
        summary,
        density,
    }
}

/// Kernel density of the sorted finite `values` as (value, density) at evenly spaced values,
/// to the data ends with `cut`, else [`VIOLIN_CUT`] bandwidths beyond. Empty if the bandwidth
/// is zero (fewer than two distinct values).
fn density_outline(st: &StatStyle, values: &[f64]) -> Vec<(f64, f64)> {
    let h = stats::kde_bandwidth(values, st.bandwidth, st.bandwidth_adjust.max(0.01));
    if !(h > 0.0 && h.is_finite()) || values.is_empty() {
        return Vec::new();
    }
    let (min, max) = (values[0], values[values.len() - 1]);
    let (lo, hi) = if st.cut {
        (min, max)
    } else {
        (min - VIOLIN_CUT * h, max + VIOLIN_CUT * h)
    };
    (0..=VIOLIN_POINTS)
        .map(|i| {
            let v = lo + (hi - lo) * i as f64 / VIOLIN_POINTS as f64;
            (v, stats::kde(values, h, v))
        })
        .collect()
}

/// Computes the ridges of the ridgeline plots in `data`: one per plot, or one per category of
/// a text X column. Over all plots the ridges are numbered from the top (the first stands at
/// n, the last at 1), and all densities share one scale, so the highest ridge of a plot is
/// `ridge_overlap` spacings high.
fn prepare_ridges(source: &dyn super::DataSource, data: &mut [PlotData]) {
    // (index into data, ridge with its unscaled density) of every ridge, top to bottom.
    let mut all: Vec<(usize, Ridge)> = Vec::new();
    for (i, d) in data.iter().enumerate() {
        let p = d.plot;
        if p.kind != PlotKind::Ridgeline {
            continue;
        }
        let texts = (!p.x_column.is_empty())
            .then(|| source.texts(p.x_sheet(), &p.x_column))
            .flatten();
        let groups: Vec<(String, Vec<f64>)> = match texts {
            Some(texts) => {
                let mut groups: Vec<(String, Vec<f64>)> = Vec::new();
                let mut index: HashMap<&str, usize> = HashMap::new();
                for (t, &v) in texts.iter().zip(d.y.iter()) {
                    let t = t.trim();
                    if t.is_empty() || !v.is_finite() {
                        continue;
                    }
                    let g = *index.entry(t).or_insert_with(|| {
                        groups.push((t.to_owned(), Vec::new()));
                        groups.len() - 1
                    });
                    groups[g].1.push(v);
                }
                groups
            }
            None => vec![(p.display_name(source), d.y.to_vec())],
        };
        for (name, values) in groups {
            let density = density_outline(&p.stat, &stats::sorted_finite(&values));
            let base = 0.0;
            all.push((
                i,
                Ridge {
                    base,
                    name,
                    density,
                },
            ));
        }
    }
    let n = all.len();
    let peak = all
        .iter()
        .flat_map(|r| r.1.density.iter().map(|p| p.1))
        .fold(0.0, f64::max);
    let mut ridges: Vec<Vec<Ridge>> = vec![Vec::new(); data.len()];
    for (j, (i, mut ridge)) in all.into_iter().enumerate() {
        let overlap = data[i].plot.stat.ridge_overlap.clamp(0.01, 100.0);
        if peak > 0.0 {
            for p in &mut ridge.density {
                p.1 *= overlap / peak;
            }
        }
        ridge.base = (n - j) as f64;
        ridges[i].push(ridge);
    }
    for (d, r) in data.iter_mut().zip(ridges) {
        if d.plot.kind == PlotKind::Ridgeline {
            d.stat = Some(StatGeom::Ridges(r));
        }
    }
}

/// The names of the ridges of the ridgeline plots in `data`, from the bottom (Y = 1) up, for
/// a category Y axis; `None` without ridgeline plots.
pub(super) fn ridge_names(data: &[PlotData]) -> Option<Vec<String>> {
    let ridges: Vec<&Ridge> = data
        .iter()
        .filter_map(|d| match &d.stat {
            Some(StatGeom::Ridges(r)) => Some(r.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    if ridges.is_empty() {
        return None;
    }
    let mut names = vec![String::new(); ridges.len()];
    for r in ridges {
        if let Some(slot) = (r.base as usize)
            .checked_sub(1)
            .and_then(|k| names.get_mut(k))
        {
            *slot = r.name.clone();
        }
    }
    Some(names)
}

fn histogram(st: &StatStyle, sorted: &[f64]) -> StatGeom {
    let edges = stats::bin_edges(
        sorted,
        st.bins,
        st.bin_count.clamp(1, stats::MAX_BINS as i64) as usize,
        st.bin_width,
        st.bin_start,
    );
    let counts = stats::bin_counts(sorted, &edges);
    let n = sorted.len() as f64;
    let mut sum = 0.0;
    let heights: Vec<f64> = counts
        .iter()
        .zip(edges.windows(2))
        .map(|(&c, e)| match st.normalize {
            HistNorm::Count => c,
            HistNorm::Probability => c / n,
            HistNorm::Density => c / (n * (e[1] - e[0])),
            HistNorm::CumulativeCount => {
                sum += c;
                sum
            }
            HistNorm::CumulativeProbability => {
                sum += c;
                sum / n
            }
        })
        .collect();
    let curve = match (edges.first(), edges.last()) {
        (Some(&first), Some(&last)) if st.curve != HistCurve::None && sorted.len() >= 2 => {
            let bin = (last - first) / (edges.len() - 1) as f64;
            // Density and distribution function of the chosen curve, and where it has run out.
            type Curve = Box<dyn Fn(f64) -> f64>;
            let (pdf, cdf, (lo, hi)): (Curve, Curve, (f64, f64)) = match st.curve {
                HistCurve::Normal => {
                    let (m, s) = (stats::mean(sorted), stats::std_dev(sorted, 1));
                    (
                        Box::new(move |x| stats::normal_pdf((x - m) / s) / s),
                        Box::new(move |x| crate::axis::normal_cdf((x - m) / s)),
                        ((m - 3.0 * s).min(first), (m + 3.0 * s).max(last)),
                    )
                }
                _ => {
                    let h = stats::kde_bandwidth(sorted, st.bandwidth, st.bandwidth_adjust);
                    let v = sorted.to_vec();
                    let w = v.clone();
                    let (min, max) = (sorted[0], sorted[sorted.len() - 1]);
                    (
                        Box::new(move |x| stats::kde(&v, h, x)),
                        Box::new(move |x| stats::kde_cdf(&w, h, x)),
                        ((min - 3.0 * h).min(first), (max + 3.0 * h).max(last)),
                    )
                }
            };
            let (lo, hi) = if st.normalize.is_cumulative() {
                (first, last)
            } else {
                (lo, hi)
            };
            (0..=CURVE_POINTS)
                .map(|i| {
                    let x = lo + (hi - lo) * i as f64 / CURVE_POINTS as f64;
                    let y = match st.normalize {
                        HistNorm::Count => n * bin * pdf(x),
                        HistNorm::Probability => bin * pdf(x),
                        HistNorm::Density => pdf(x),
                        HistNorm::CumulativeCount => n * cdf(x),
                        HistNorm::CumulativeProbability => cdf(x),
                    };
                    (x, y)
                })
                .filter(|(_, y)| y.is_finite())
                .collect()
        }
        _ => Vec::new(),
    };
    StatGeom::Hist {
        edges,
        heights,
        curve,
    }
}

impl HistNorm {
    fn is_cumulative(self) -> bool {
        matches!(
            self,
            HistNorm::CumulativeCount | HistNorm::CumulativeProbability
        )
    }
}

impl StatGeom {
    /// Points the axis ranges must include, in data units.
    pub(super) fn extent_points(&self) -> Vec<(f64, f64)> {
        match self {
            StatGeom::Hist {
                edges,
                heights,
                curve,
            } => {
                let mut pts: Vec<(f64, f64)> = edges.iter().map(|e| (*e, 0.0)).collect();
                pts.extend(edges.windows(2).zip(heights).map(|(e, h)| (e[0], *h)));
                pts.extend(curve.iter().copied());
                pts
            }
            StatGeom::Groups(groups) => groups
                .iter()
                .flat_map(|g| {
                    let (lo, hi) = (g.center - g.half, g.center + g.half);
                    let mut pts: Vec<(f64, f64)> = Vec::new();
                    if let (Some(a), Some(b)) = (g.values.first(), g.values.last()) {
                        pts.extend([(lo, *a), (hi, *b)]);
                    }
                    if let (Some(a), Some(b)) = (g.density.first(), g.density.last()) {
                        pts.extend([(lo, a.0), (hi, b.0)]);
                    }
                    pts
                })
                .collect(),
            StatGeom::Qq { pts, .. } => pts.clone(),
            StatGeom::Ecdf { xs } => match (xs.first(), xs.last()) {
                (Some(a), Some(b)) => vec![(*a, 0.0), (*b, 1.0)],
                _ => Vec::new(),
            },
            StatGeom::Ridges(ridges) => ridges
                .iter()
                .flat_map(|r| {
                    let top = r.density.iter().map(|p| p.1).fold(0.0, f64::max);
                    match (r.density.first(), r.density.last()) {
                        (Some(a), Some(b)) => vec![(a.0, r.base), (b.0, r.base + top)],
                        _ => Vec::new(),
                    }
                })
                .collect(),
        }
    }

    /// `true` if the Y range should include zero (bars start there).
    pub(super) fn starts_at_zero(&self) -> bool {
        matches!(self, StatGeom::Hist { .. } | StatGeom::Ecdf { .. })
    }
}

/// Draws a statistical plot into `out` (the clipped plot area).
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    geom: &StatGeom,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let plot = d.plot;
    let st = &plot.stat;
    let pt = |a: f64, b: f64| Point::new(x.to_pt(a), y.to_pt(b));
    match geom {
        StatGeom::Hist {
            edges,
            heights,
            curve,
        } => {
            let zero = y.to_pt(0.0);
            let base = if zero.is_finite() {
                zero.clamp(y.a.min(y.b), y.a.max(y.b))
            } else {
                // No zero (log axis): bars start at the low end, wherever reversing put it.
                y.to_pt(y.lo)
            };
            let mut bars = BezPath::new();
            for (e, h) in edges.windows(2).zip(heights) {
                let (x0, x1, top) = (x.to_pt(e[0]), x.to_pt(e[1]), y.to_pt(*h));
                if !(x0.is_finite() && x1.is_finite() && top.is_finite()) || *h == 0.0 {
                    continue;
                }
                bars.extend(Rect::new(x0, top.min(base), x1, top.max(base)).path_elements(0.1));
            }
            if plot.fill.visible {
                push_fill(out, bars.clone(), plot.fill.color, id);
            }
            push_line(out, bars, &plot.line, Cap::Butt, id);
            let pts: Vec<Point> = curve
                .iter()
                .map(|(a, b)| pt(*a, *b))
                .filter(|p| p.is_finite())
                .collect();
            push_line(out, polyline(&pts), &st.overlay, Cap::Round, id);
        }
        StatGeom::Groups(groups) => {
            for (gi, g) in groups.iter().enumerate() {
                match plot.kind {
                    PlotKind::Box => draw_box(out, d, g, x, y, id),
                    PlotKind::Violin => draw_violin(out, d, g, x, y, id),
                    _ => draw_strip(out, d, g, gi, x, y, id),
                }
            }
        }
        StatGeom::Qq { pts, line } => {
            if let Some((slope, intercept)) = line {
                let ends: Vec<Point> = [x.lo, x.hi]
                    .iter()
                    .map(|q| pt(*q, intercept + slope * q))
                    .collect();
                if ends.iter().all(|p| p.is_finite()) {
                    push_line(out, polyline(&ends), &st.overlay, Cap::Butt, id);
                }
            }
            let marks = pts
                .iter()
                .map(|(a, b)| pt(*a, *b))
                .filter(|p| p.is_finite());
            draw_symbols(out, marks, &plot.symbol, id);
        }
        StatGeom::Ecdf { xs } => {
            let n = xs.len() as f64;
            let mut pts = Vec::with_capacity(2 * xs.len() + 1);
            if let Some(&first) = xs.first() {
                pts.push(pt(first, 0.0));
            }
            for (i, v) in xs.iter().enumerate() {
                if st.steps {
                    pts.push(pt(*v, i as f64 / n));
                }
                pts.push(pt(*v, (i + 1) as f64 / n));
            }
            pts.retain(|p| p.is_finite());
            push_line(out, polyline(&pts), &plot.line, Cap::Butt, id);
        }
        StatGeom::Ridges(ridges) => {
            // Top to bottom, so every ridge covers the lower part of the one above.
            for r in ridges {
                let base = y.to_pt(r.base);
                let curve: Vec<Point> = r
                    .density
                    .iter()
                    .map(|(v, h)| pt(*v, r.base + h))
                    .filter(|p| p.is_finite())
                    .collect();
                let (Some(first), Some(last)) = (curve.first(), curve.last()) else {
                    continue;
                };
                if curve.len() < 2 || !base.is_finite() {
                    continue;
                }
                let mut area = polyline(&curve);
                area.line_to((last.x, base));
                area.line_to((first.x, base));
                area.close_path();
                if plot.fill.visible {
                    push_fill(out, area, plot.fill.color, id);
                }
                let mut outline = polyline(&curve);
                outline.move_to((first.x, base));
                outline.line_to((last.x, base));
                push_line(out, outline, &plot.line, Cap::Butt, id);
            }
        }
    }
}

/// X page coordinates of the left and right edge of a group's box.
fn edges(g: &Group, x: &AxisMap) -> (f64, f64) {
    (x.to_pt(g.center - g.half), x.to_pt(g.center + g.half))
}

fn draw_box(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    g: &Group,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let (plot, st) = (d.plot, &d.plot.stat);
    let Some(s) = &g.summary else { return };
    let (x0, x1) = edges(g, x);
    let cx = x.to_pt(g.center);
    let (q1, med, q3) = (y.to_pt(s.q1), y.to_pt(s.median), y.to_pt(s.q3));
    if ![x0, x1, cx, q1, med, q3].iter().all(|v| v.is_finite()) {
        return;
    }
    let mut body = BezPath::new();
    let inset = if st.notch { (x1 - x0) * 0.25 } else { 0.0 };
    if st.notch {
        // Notches stay inside the box (they may reach beyond the quartiles for small n).
        let (lo, hi) = (s.q1.min(s.q3), s.q1.max(s.q3));
        let (n0, n1) = (
            y.to_pt(s.notch_lo.clamp(lo, hi)),
            y.to_pt(s.notch_hi.clamp(lo, hi)),
        );
        let p = [
            (x0, q1),
            (x1, q1),
            (x1, n0),
            (x1 - inset, med),
            (x1, n1),
            (x1, q3),
            (x0, q3),
            (x0, n1),
            (x0 + inset, med),
            (x0, n0),
        ];
        body = polyline(&p.map(Point::from));
        body.close_path();
    } else {
        body.extend(Rect::new(x0, q1.min(q3), x1, q1.max(q3)).path_elements(0.1));
    }
    if plot.fill.visible {
        push_fill(out, body.clone(), plot.fill.color, id);
    }
    push_line(out, body, &plot.line, Cap::Butt, id);
    // Whiskers with caps of half the box width.
    let mut whiskers = BezPath::new();
    let cap = (x1 - x0) / 4.0;
    for (from, to) in [(s.q1, s.whisker_lo), (s.q3, s.whisker_hi)] {
        let (a, b) = (y.to_pt(from), y.to_pt(to));
        if a.is_finite() && b.is_finite() && from != to {
            whiskers.move_to((cx, a));
            whiskers.line_to((cx, b));
            whiskers.move_to((cx - cap, b));
            whiskers.line_to((cx + cap, b));
        }
    }
    push_line(out, whiskers, &plot.line, Cap::Butt, id);
    let mut median = BezPath::new();
    median.move_to((x0 + inset, med));
    median.line_to((x1 - inset, med));
    push_line(out, median, &st.overlay, Cap::Butt, id);
    if st.outliers {
        let pts = s.outliers.iter().map(|v| Point::new(cx, y.to_pt(*v)));
        draw_symbols(out, pts.filter(|p| p.is_finite()), &plot.symbol, id);
    }
    draw_mean(out, d, g, x, y, id);
}

fn draw_mean(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    g: &Group,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let st = &d.plot.stat;
    if let (true, Some(s)) = (st.show_mean, &g.summary) {
        let p = Point::new(x.to_pt(g.center), y.to_pt(s.mean));
        if p.is_finite() {
            draw_symbols(out, std::iter::once(p), &st.mean_symbol, id);
        }
    }
}

fn draw_violin(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    g: &Group,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let (plot, st) = (d.plot, &d.plot.stat);
    let (x0, x1) = edges(g, x);
    let cx = x.to_pt(g.center);
    let half = (x1 - x0) / 2.0;
    if !(cx.is_finite() && half.is_finite()) {
        return;
    }
    // Half width of the violin at value `v` in points.
    let width_at = |v: f64| -> f64 {
        let k = g.density.partition_point(|p| p.0 < v);
        match (
            k.checked_sub(1).and_then(|i| g.density.get(i)),
            g.density.get(k),
        ) {
            (Some(a), Some(b)) if b.0 > a.0 => half * (a.1 + (b.1 - a.1) * (v - a.0) / (b.0 - a.0)),
            (_, Some(b)) if b.0 == v => half * b.1,
            _ => 0.0,
        }
    };
    if !g.density.is_empty() {
        let right: Vec<Point> = g
            .density
            .iter()
            .map(|(v, w)| Point::new(cx + half * w, y.to_pt(*v)))
            .collect();
        let left = g
            .density
            .iter()
            .rev()
            .map(|(v, w)| Point::new(cx - half * w, y.to_pt(*v)));
        let mut pts = right;
        pts.extend(left);
        pts.retain(|p| p.is_finite());
        let mut path = polyline(&pts);
        path.close_path();
        if plot.fill.visible {
            push_fill(out, path.clone(), plot.fill.color, id);
        }
        push_line(out, path, &plot.line, Cap::Butt, id);
    }
    let Some(s) = &g.summary else { return };
    let ov = &st.overlay;
    match st.inner {
        ViolinInner::Box => {
            let w = (half * 0.12).max(1.5);
            let (q1, q3) = (y.to_pt(s.q1), y.to_pt(s.q3));
            let mut whisker = BezPath::new();
            whisker.move_to((cx, y.to_pt(s.whisker_lo)));
            whisker.line_to((cx, y.to_pt(s.whisker_hi)));
            push_line(out, whisker, ov, Cap::Butt, id);
            let r = Rect::new(cx - w, q1.min(q3), cx + w, q1.max(q3));
            if r.is_finite() {
                push_fill(out, r.to_path(0.1), ov.color, id);
            }
            let dot = crate::style::Symbol {
                shape: SymbolShape::Circle,
                size: (w * 1.6).max(3.0),
                fill: novaplot_core::Color::WHITE,
                edge: ov.color,
                edge_width: 0.0,
                visible: true,
            };
            let p = Point::new(cx, y.to_pt(s.median));
            if p.is_finite() {
                draw_symbols(out, std::iter::once(p), &dot, id);
            }
        }
        ViolinInner::Quartiles => {
            let dashed = crate::style::LineStyle {
                dash: Dash::Dash,
                width: ov.width.min(1.0),
                ..ov.clone()
            };
            for (v, style) in [(s.q1, &dashed), (s.median, ov), (s.q3, &dashed)] {
                let (p, w) = (y.to_pt(v), width_at(v));
                if p.is_finite() && w > 0.0 {
                    let mut l = BezPath::new();
                    l.move_to((cx - w, p));
                    l.line_to((cx + w, p));
                    push_line(out, l, style, Cap::Butt, id);
                }
            }
        }
        ViolinInner::Points => {
            let small = crate::style::Symbol {
                size: plot.symbol.size.min(3.0),
                ..plot.symbol.clone()
            };
            let pts = g.values.iter().map(|v| Point::new(cx, y.to_pt(*v)));
            draw_symbols(out, pts.filter(|p| p.is_finite()), &small, id);
        }
        ViolinInner::None => {}
    }
    draw_mean(out, d, g, x, y, id);
}

fn draw_strip(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    g: &Group,
    gi: usize,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let st = &d.plot.stat;
    let spread = 2.0 * g.half * st.jitter.clamp(0.0, 100.0) / 100.0;
    let seed = (st.seed as u64) ^ ((gi as u64) << 32);
    let pts = g.values.iter().enumerate().map(|(i, v)| {
        let j = stats::jitter(seed, i as u64);
        Point::new(x.to_pt(g.center + j * spread), y.to_pt(*v))
    });
    draw_symbols(out, pts.filter(|p| p.is_finite()), &d.plot.symbol, id);
}
