//! Data plots: lines, symbols, columns and areas.

use std::borrow::Cow;
use std::collections::HashMap;

use novaplot_render::kurbo::{BezPath, Cap, Circle, PathEl, Point, Rect, Shape, Stroke};
use novaplot_render::{ObjectId, Primitive, StrokePath};

use super::axes::{AxisMap, PlotData};
use super::{color, polyline, push_fill, push_line};
use crate::graph::PlotKind;
use crate::style::{Symbol, SymbolShape};

/// Above this many points, scatter symbols are thinned when decimating (overlapping symbols
/// carry no information).
const MAX_SYMBOLS: usize = 5000;

/// Object ids of a plot and of its parts.
pub(super) struct PlotIds {
    /// The plot (line, symbols, columns, area).
    pub plot: ObjectId,
    /// Error bars or band.
    pub errors: ObjectId,
    /// Drop lines.
    pub drop_lines: ObjectId,
    /// Data labels.
    pub labels: ObjectId,
    /// Level labels of a contour plot.
    pub contour_labels: ObjectId,
}

/// Most data labels drawn for one plot (more would only be unreadable ink).
const MAX_LABELS: usize = 2000;

/// Draws one plot into `out` (the clipped plot area). `view` is the area the drawing is
/// clipped to, if any.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_plot(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    (x, y): (&AxisMap, &AxisMap),
    ids: &PlotIds,
    view: Option<Rect>,
    opts: &super::SceneOptions,
    mut picks: Option<&mut Vec<(usize, Point)>>,
    rows: Option<(&[usize], bool)>,
) {
    // Aggregate charts do not have a one-to-one mapping between source rows and marks.
    if rows.is_some_and(|(_, front)| front)
        && (d.stat.is_some()
            || d.field.is_some()
            || d.plot.kind == PlotKind::Streamline
            || d.bins.is_some())
    {
        return;
    }
    let id = ids.plot;
    let plot = d.plot;
    let dimmed = if picks.is_some() {
        &opts.dimmed_pick_points[..]
    } else {
        &[]
    };
    if let Some(geom) = &d.stat {
        super::stat::draw(out, d, geom, x, y, id);
        return;
    }
    if let Some(field) = &d.field {
        super::contour::draw(out, plot, field, x, y, id, ids.contour_labels, view);
        return;
    }
    if let Some(vd) = &d.vector {
        super::vector::draw(out, d, vd, x, y, id, rows);
        return;
    }
    if let Some(stock) = &d.stock {
        super::stock::draw(out, d, stock, x, y, id, rows);
        return;
    }
    if let Some(bins) = &d.bins {
        super::bins2d::draw(out, plot, bins, x, y, id);
        return;
    }
    let decim = opts.decimate_px_width.filter(|w| *w > 0.0 && w.is_finite());
    // When decimating a clipped plot, what lies outside the clip is left out, and dense
    // error bars and drop lines are drawn as their pixel envelope.
    let cull = decim.zip(view.filter(|v| v.is_finite()));
    let is_column = plot.kind == PlotKind::Column;
    // Horizontal shift of side-by-side columns (and their error bars and labels), in points.
    // Only columns need the point spacing (it sorts all X positions).
    let spacing = || d.bar.spacing.unwrap_or_else(|| point_spacing([d], x));
    let (bar_w, shift) = if !is_column {
        (0.0, 0.0)
    } else if d.bar.n > 1 {
        let group = spacing() * (1.0 - d.bar.gap).clamp(0.05, 1.0);
        let w = group / d.bar.n as f64;
        (
            w * plot.column_width / 100.0,
            -group / 2.0 + w * (d.bar.k as f64 + 0.5),
        )
    } else {
        (spacing() * plot.column_width / 100.0, 0.0)
    };
    let (xm, ym) = (x.mapper(), y.mapper());
    let (xs, ys) = (&d.x[..d.len], &d.y[..d.len]);
    let point = |i: usize| -> Option<Point> {
        let v = if is_column { d.top(i) } else { ys[i] };
        let p = Point::new(xm.to_pt(xs[i]) + shift, ym.to_pt(v));
        p.is_finite().then_some(p)
    };
    // The page position of every point, for the parts drawn per point. A plain line does
    // without and streams its points straight into the runs below.
    let dl = &plot.drop_lines;
    let per_point = is_column
        || plot.kind.uses_symbols()
        || d.ey.is_some()
        || d.ex.is_some()
        || plot.labels.visible
        || dl.vertical.visible
        || dl.horizontal.visible;
    let pts: Vec<Option<Point>> = if per_point {
        (0..d.len).map(point).collect()
    } else {
        Vec::new()
    };
    // Points in the left-out range of a break get no symbols, labels, error bars or drop
    // lines: those would stick out of the (clipped) gap.
    let marks: Cow<[Option<Point>]> = if x.breaks.is_empty() && y.breaks.is_empty() {
        Cow::Borrowed(&pts)
    } else {
        pts.iter()
            .enumerate()
            .map(|(i, p)| p.filter(|_| !x.in_break(d.x[i]) && !y.in_break(d.y[i])))
            .collect()
    };
    // Runs of valid points (lines and areas only), decimated.
    let mut runs: Vec<Vec<Point>> = Vec::new();
    if plot.kind.uses_line() || plot.kind == PlotKind::Area {
        // Areas are filled down to the baseline, so they keep every point.
        let line_view = cull
            .filter(|_| plot.kind != PlotKind::Area)
            .map(|(_, v)| v.inflate(plot.line.width.abs() + 1.0, plot.line.width.abs() + 1.0));
        let mut run = Vec::new();
        let mut flush = |run: &mut Vec<(usize, Point)>| {
            if let Some(v) = line_view {
                cull_outside(run, v, |p| p.1);
            }
            if !run.is_empty() {
                let drawn = match decim {
                    Some(w) => decimate_by(run, w, |p| p.1),
                    None => std::mem::take(run),
                };
                if let Some(picks) = picks.as_deref_mut() {
                    picks.extend_from_slice(&drawn);
                }
                runs.push(drawn.into_iter().map(|(_, p)| p).collect());
                run.clear();
            }
        };
        let add = |(row, p): (usize, Option<Point>)| match p {
            Some(p) => run.push((row, p)),
            None => flush(&mut run),
        };
        if per_point {
            pts.iter().copied().enumerate().for_each(add);
        } else {
            (0..d.len).map(|i| (i, point(i))).for_each(add);
        }
        flush(&mut run);
    }
    // Columns and areas start at zero, or at the axis start where zero is outside the scale.
    let zero = y.to_pt(0.0);
    let baseline = if zero.is_finite() {
        zero.clamp(y.a.min(y.b), y.a.max(y.b))
    } else {
        // The low end, wherever reversing put it.
        y.to_pt(y.lo)
    };

    let keep =
        |i: usize| rows.is_none_or(|(indices, front)| indices.binary_search(&i).is_ok() == front);
    let shown_marks = if rows.is_some() {
        Cow::Owned(
            marks
                .iter()
                .enumerate()
                .map(|(i, p)| p.filter(|_| keep(i)))
                .collect::<Vec<_>>(),
        )
    } else {
        Cow::Borrowed(marks.as_ref())
    };
    let clip_run = |out: &mut Vec<Primitive>, start| {
        if let Some((indices, front)) = rows {
            super::row_fragments::clip_run(
                out,
                start,
                indices
                    .iter()
                    .filter_map(|&i| (i < d.len).then(|| point(i)).flatten()),
                front,
                Rect::from_points((x.a, y.a), (x.b, y.b)),
                plot.line.width,
            );
        }
    };
    draw_drop_lines(out, d, &shown_marks, x, y, ids.drop_lines, cull);
    if plot.kind.is_stem() {
        draw_stems(out, plot, &shown_marks, y, id);
    }

    if plot.kind == PlotKind::Area && plot.fill.visible {
        let mut path = BezPath::new();
        for run in runs.iter().filter(|r| r.len() >= 2) {
            path.move_to((run[0].x, baseline));
            for p in run {
                path.line_to(*p);
            }
            path.line_to((run[run.len() - 1].x, baseline));
            path.close_path();
        }
        let start = out.len();
        push_fill(out, path, plot.fill.color, id);
        clip_run(out, start);
    }

    if is_column {
        // Bars thinner than a decimation column are merged per column while they overlap:
        // the same pixels, but a few thousand rectangles instead of millions.
        let merge = decim.filter(|w| bar_w < *w);
        let mut bars = BezPath::new();
        let mut pending: Option<(f64, Rect)> = None;
        for (i, p) in pts.iter().enumerate() {
            let Some(p) = p.filter(|_| keep(i)) else {
                continue;
            };
            // A base the scale cannot show (0 on a log axis) is the baseline.
            let bottom = match &d.bar.base {
                Some(base) => Some(y.to_pt(base[i]))
                    .filter(|v| v.is_finite())
                    .unwrap_or(baseline),
                None => baseline,
            };
            if !bottom.is_finite() {
                continue;
            }
            let r = Rect::new(
                p.x - bar_w / 2.0,
                p.y.min(bottom),
                p.x + bar_w / 2.0,
                p.y.max(bottom),
            );
            let Some(w) = merge else {
                bars.extend(r.path_elements(0.1));
                continue;
            };
            let col = (p.x / w).floor();
            pending = match pending {
                Some((c, m)) if c == col && r.y0 <= m.y1 && r.y1 >= m.y0 => Some((c, m.union(r))),
                Some((_, m)) => {
                    bars.extend(m.path_elements(0.1));
                    Some((col, r))
                }
                None => Some((col, r)),
            };
        }
        if let Some((_, m)) = pending {
            bars.extend(m.path_elements(0.1));
        }
        if plot.fill.visible {
            push_fill(out, bars.clone(), plot.fill.color, id);
        }
        push_line(out, bars, &plot.line, Cap::Butt, id);
    }

    let band = plot.errors.style == crate::graph::ErrorStyle::Band;
    if band {
        let start = out.len();
        draw_errors(out, d, &pts, y, ids.errors, None, decim);
        clip_run(out, start);
    }

    if plot.kind.uses_line() {
        let mut path = BezPath::new();
        for run in runs.iter().filter(|r| r.len() >= 2) {
            path.extend(polyline(run).elements().iter().copied());
        }
        let start = out.len();
        push_line(out, path, &plot.line, Cap::Round, id);
        clip_run(out, start);
    }

    let err_env = envelope_grid(&plot.errors.line, cull);
    if !band {
        draw_errors(out, d, &shown_marks, y, ids.errors, err_env, None);
    }
    draw_x_errors(out, d, &shown_marks, x, ids.errors, err_env);

    if plot.kind.uses_symbols() {
        let s = &plot.symbol;
        let largest = d.sizes.as_ref().map_or(s.size, |_| {
            plot.modifiers.size_min.max(plot.modifiers.size_max)
        });
        let reach = largest.abs() + s.edge_width.abs().max(0.75);
        let shown = cull.map(|(_, v)| v.inflate(reach, reach));
        let valid = || {
            marks
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.map(|p| (i, p)))
                .filter(move |(_, p)| shown.is_none_or(|v| v.contains(*p)))
        };
        let step = match decim {
            Some(_) => (valid().count() / MAX_SYMBOLS).max(1),
            None => 1,
        };
        let drawn = valid().step_by(step).filter(|(i, _)| keep(*i));
        if let Some(picks) = picks {
            picks.extend(
                drawn
                    .clone()
                    .filter(|(i, _)| d.sizes.as_ref().is_none_or(|sizes| sizes[*i].is_some())),
            );
        }
        if d.colors.is_some() || d.sizes.is_some() || !dimmed.is_empty() {
            draw_modified_symbols(out, drawn, d, id, dimmed);
        } else {
            draw_symbols(out, drawn.map(|(_, p)| p), &plot.symbol, id);
        }
    }

    draw_labels(out, d, &shown_marks, y, ids.labels, view);
}

/// The stems of a lollipop chart (plot line, from the baseline to every point) or the guide
/// lines of a dot plot (across the plot area through every point).
fn draw_stems(
    out: &mut Vec<Primitive>,
    plot: &crate::graph::Plot,
    marks: &[Option<Point>],
    y: &AxisMap,
    id: ObjectId,
) {
    let (lo, hi) = (y.a.min(y.b), y.a.max(y.b));
    let (span, style) = if plot.kind == PlotKind::Lollipop {
        let base = y.to_pt(plot.stem.baseline);
        // A baseline the scale cannot show (0 on a log axis) is the low end.
        let base = if base.is_finite() {
            base.clamp(lo, hi)
        } else {
            y.to_pt(y.lo)
        };
        (Some(base), &plot.line)
    } else {
        (None, &plot.stem.guide)
    };
    let mut path = BezPath::new();
    for p in marks.iter().flatten() {
        let (a, b) = match span {
            Some(base) => (base, p.y),
            None => (lo, hi),
        };
        path.move_to((p.x, a));
        path.line_to((p.x, b));
    }
    push_line(out, path, style, Cap::Butt, id);
}

/// Smallest distance between neighbouring X positions of the plots in points (20 pt if there
/// is none).
pub(super) fn point_spacing<'a, 'p: 'a>(
    plots: impl IntoIterator<Item = &'a PlotData<'p>>,
    x: &AxisMap,
) -> f64 {
    let xm = x.mapper();
    let mut xs: Vec<f64> = plots
        .into_iter()
        .flat_map(|d| d.x[..d.len].iter())
        .map(|v| xm.to_pt(*v))
        .filter(|v| v.is_finite())
        .collect();
    xs.sort_by(f64::total_cmp);
    let dx = xs
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 1e-6)
        .fold(f64::INFINITY, f64::min);
    if dx.is_finite() { dx } else { 20.0 }
}

/// Pixel size and clip area for drawing strokes of style `s` as their pixel envelope
/// (see [`super::envelope`]); `None` for dashed strokes, whose dashes would change.
fn envelope_grid(s: &crate::style::LineStyle, cull: Option<(f64, Rect)>) -> Option<(f64, Rect)> {
    cull.filter(|_| s.dash.pattern().is_empty())
}

/// Axis-parallel strokes collected for one primitive: drawn one by one, or (with `grid`) as
/// their pixel envelope.
struct Strokes {
    path: BezPath,
    grid: Option<(f64, Rect)>,
    half: f64,
    /// Vertical `(x, y0, y1)` and horizontal `(y, x0, x1)` strokes, with `grid` only.
    vertical: Vec<(f64, f64, f64)>,
    horizontal: Vec<(f64, f64, f64)>,
}

impl Strokes {
    /// Strokes of `style`, with room for about `vertical` and `horizontal` of them.
    fn new(
        style: &crate::style::LineStyle,
        grid: Option<(f64, Rect)>,
        (vertical, horizontal): (usize, usize),
    ) -> Self {
        let room = |n: usize| if grid.is_some() { n } else { 0 };
        Self {
            path: BezPath::new(),
            grid,
            half: style.width.abs() / 2.0,
            vertical: Vec::with_capacity(room(vertical)),
            horizontal: Vec::with_capacity(room(horizontal)),
        }
    }

    fn vertical(&mut self, x: f64, y0: f64, y1: f64) {
        if self.grid.is_some() {
            self.vertical.push((x, y0, y1));
        } else {
            self.path.move_to((x, y0));
            self.path.line_to((x, y1));
        }
    }

    fn horizontal(&mut self, y: f64, x0: f64, x1: f64) {
        if self.grid.is_some() {
            self.horizontal.push((y, x0, x1));
        } else {
            self.path.move_to((x0, y));
            self.path.line_to((x1, y));
        }
    }

    fn finish(self) -> BezPath {
        let Some((px, view)) = self.grid else {
            return self.path;
        };
        let mut path = self.path;
        super::envelope::envelope(self.vertical, px, self.half, view, |x, a, b| {
            path.move_to((x, a));
            path.line_to((x, b));
        });
        let transposed = Rect::new(view.y0, view.x0, view.y1, view.x1);
        super::envelope::envelope(self.horizontal, px, self.half, transposed, |y, a, b| {
            path.move_to((a, y));
            path.line_to((b, y));
        });
        path
    }
}

/// Vertical error bars with caps, or the error band. With `grid`, bars are drawn as their
/// pixel envelope; with `decim`, both edges of the band are decimated like lines.
fn draw_errors(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<Point>],
    y: &AxisMap,
    id: ObjectId,
    grid: Option<(f64, Rect)>,
    decim: Option<f64>,
) {
    let Some((plus, minus)) = &d.ey else { return };
    let e = &d.plot.errors;
    let ym = y.mapper();
    let ends = |i: usize| -> Option<(f64, f64)> {
        let top = d.top(i);
        let (p, m) = (plus.get(i).copied()?, minus.get(i).copied()?);
        let (hi, lo) = (ym.to_pt(top + p.abs()), ym.to_pt(top - m.abs()));
        (hi.is_finite() && lo.is_finite()).then_some((hi, lo))
    };
    match e.style {
        crate::graph::ErrorStyle::Bars => {
            let c = e.cap / 2.0;
            let caps = if c > 0.0 { 2 * pts.len() } else { 0 };
            let mut strokes = Strokes::new(&e.line, grid, (pts.len(), caps));
            for (i, p) in pts.iter().enumerate() {
                let (Some(p), Some((hi, lo))) = (p, ends(i)) else {
                    continue;
                };
                strokes.vertical(p.x, hi, lo);
                if c > 0.0 {
                    for v in [hi, lo] {
                        strokes.horizontal(v, p.x - c, p.x + c);
                    }
                }
            }
            push_line(out, strokes.finish(), &e.line, Cap::Butt, id);
        }
        crate::graph::ErrorStyle::Band => {
            if !e.fill.visible {
                return;
            }
            let mut path = BezPath::new();
            let mut run: Vec<(f64, f64, f64)> = Vec::new();
            let flush = |run: &mut Vec<(f64, f64, f64)>, path: &mut BezPath| {
                if run.len() >= 2 {
                    let edge = |f: fn(&(f64, f64, f64)) -> f64| -> Vec<Point> {
                        let pts: Vec<Point> = run.iter().map(|e| Point::new(e.0, f(e))).collect();
                        match decim {
                            Some(w) => decimate(&pts, w),
                            None => pts,
                        }
                    };
                    let (upper, lower) = (edge(|e| e.1), edge(|e| e.2));
                    path.move_to(upper[0]);
                    for p in &upper[1..] {
                        path.line_to(*p);
                    }
                    for p in lower.iter().rev() {
                        path.line_to(*p);
                    }
                    path.close_path();
                }
                run.clear();
            };
            for (i, p) in pts.iter().enumerate() {
                match (p, ends(i)) {
                    (Some(p), Some((hi, lo))) => run.push((p.x, hi, lo)),
                    _ => flush(&mut run, &mut path),
                }
            }
            flush(&mut run, &mut path);
            push_fill(out, path, e.fill.color, id);
        }
    }
}

/// Horizontal error bars from the X error column.
fn draw_x_errors(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<Point>],
    x: &AxisMap,
    id: ObjectId,
    grid: Option<(f64, Rect)>,
) {
    let Some(ex) = &d.ex else { return };
    let e = &d.plot.errors;
    let c = e.cap / 2.0;
    let xm = x.mapper();
    let caps = if c > 0.0 { 2 * pts.len() } else { 0 };
    let mut strokes = Strokes::new(&e.line, grid, (caps, pts.len()));
    for (i, p) in pts.iter().enumerate() {
        let (Some(p), Some(err)) = (p, ex.get(i)) else {
            continue;
        };
        let shift = p.x - xm.to_pt(d.x[i]);
        let (l, r) = (
            xm.to_pt(d.x[i] - err.abs()) + shift,
            xm.to_pt(d.x[i] + err.abs()) + shift,
        );
        if !(l.is_finite() && r.is_finite()) {
            continue;
        }
        strokes.horizontal(p.y, l, r);
        if c > 0.0 {
            for v in [l, r] {
                strokes.vertical(v, p.y - c, p.y + c);
            }
        }
    }
    push_line(out, strokes.finish(), &e.line, Cap::Butt, id);
}

/// Drop lines from each point to the bottom (vertical) and left (horizontal) edge. With
/// `cull`, they are drawn as their pixel envelope.
fn draw_drop_lines(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<Point>],
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
    cull: Option<(f64, Rect)>,
) {
    let dl = &d.plot.drop_lines;
    for (style, vertical) in [(&dl.vertical, true), (&dl.horizontal, false)] {
        if !style.visible {
            continue;
        }
        let n = if vertical {
            (pts.len(), 0)
        } else {
            (0, pts.len())
        };
        let mut strokes = Strokes::new(style, envelope_grid(style, cull), n);
        for p in pts.iter().flatten() {
            if vertical {
                strokes.vertical(p.x, p.y, y.a);
            } else {
                strokes.horizontal(p.y, p.x, x.a);
            }
        }
        push_line(out, strokes.finish(), style, Cap::Butt, id);
    }
}

/// Leaves out the points of the polyline `run` that do not change what is drawn inside
/// `view`: of every stretch of consecutive points beyond one edge of `view` (all left of it,
/// all above it, …) only the first and the last point are kept. The segment between them
/// lies beyond that edge as well, as did the left-out ones. `view` must include the stroke
/// width.
fn cull_outside<T: Copy>(run: &mut Vec<T>, view: Rect, point: impl Fn(T) -> Point) {
    let code = |item: T| {
        let p = point(item);
        u8::from(p.x < view.x0)
            | u8::from(p.x > view.x1) << 1
            | u8::from(p.y < view.y0) << 2
            | u8::from(p.y > view.y1) << 3
    };
    let n = run.len();
    let (mut i, mut w) = (0, 0);
    while i < n {
        let mut common = code(run[i]);
        if common == 0 {
            run[w] = run[i];
            (i, w) = (i + 1, w + 1);
            continue;
        }
        let first = i;
        i += 1;
        while i < n && common & code(run[i]) != 0 {
            common &= code(run[i]);
            i += 1;
        }
        run[w] = run[first];
        w += 1;
        if i - 1 > first {
            run[w] = run[i - 1];
            w += 1;
        }
    }
    run.truncate(w);
}

/// Data labels at the points: the label column's text, or the Y value. With `view` (the clip
/// area), points far outside it get no label and do not count towards [`MAX_LABELS`].
fn draw_labels(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<Point>],
    y: &AxisMap,
    id: ObjectId,
    view: Option<Rect>,
) {
    use crate::graph::LabelPosition;
    use novaplot_text::Anchor;
    let l = &d.plot.labels;
    if !l.visible {
        return;
    }
    let (dx, dy, anchor) = match l.position {
        LabelPosition::Above => (0.0, -l.offset, Anchor::Bottom),
        LabelPosition::Below => (0.0, l.offset, Anchor::Top),
        LabelPosition::Left => (-l.offset, 0.0, Anchor::Right),
        LabelPosition::Right => (l.offset, 0.0, Anchor::Left),
        LabelPosition::Center => (0.0, 0.0, Anchor::Center),
    };
    // A label anchored this far outside the view cannot reach into it.
    let reach = l.offset.abs() + 20.0 * l.font.size.abs().max(1.0);
    let shown = view.map(|v| v.inflate(reach, reach));
    let mut drawn = 0;
    for (i, p) in pts.iter().enumerate() {
        let Some(p) = p else { continue };
        if shown.is_some_and(|v| !v.contains(*p)) {
            continue;
        }
        if drawn >= MAX_LABELS {
            break;
        }
        drawn += 1;
        let text = match &d.label_texts {
            Some(t) => t.get(i).cloned().unwrap_or_default(),
            None => super::axes::format_sig(d.y[i], l.digits),
        };
        if text.is_empty() {
            continue;
        }
        // Above or below: clear the error bar of the point.
        let mut p = *p;
        if let Some((plus, minus)) = &d.ey
            && d.plot.errors.style == crate::graph::ErrorStyle::Bars
        {
            let top = d.top(i);
            match l.position {
                LabelPosition::Above => {
                    let hi = y.to_pt(top + plus.get(i).copied().unwrap_or(0.0).abs());
                    if hi.is_finite() {
                        p.y = p.y.min(hi);
                    }
                }
                LabelPosition::Below => {
                    let lo = y.to_pt(top - minus.get(i).copied().unwrap_or(0.0).abs());
                    if lo.is_finite() {
                        p.y = p.y.max(lo);
                    }
                }
                _ => {}
            }
        }
        super::draw_text(out, p + (dx, dy), anchor, &text, &l.font, 0.0, id);
    }
}

/// Draws the symbols of `(row, point)` with colour and size from the modifier columns of `d`.
/// Symbols of equal colour and size share one fill and one outline primitive; groups are
/// drawn in the order of their first point. A symbol whose edge has the fill colour takes the
/// mapped colour for both.
pub(super) fn draw_modified_symbols(
    out: &mut Vec<Primitive>,
    pts: impl Iterator<Item = (usize, Point)>,
    d: &PlotData,
    id: ObjectId,
    dimmed: &[usize],
) {
    let s = &d.plot.symbol;
    let mut groups: Vec<(Symbol, Vec<Point>)> = Vec::new();
    let mut index: HashMap<([u8; 4], u64, bool), usize> = HashMap::new();
    for (i, p) in pts {
        let size = match &d.sizes {
            Some(sizes) => match sizes.get(i).copied().flatten() {
                Some(v) => v,
                None => continue,
            },
            None => s.size,
        };
        let fill = d
            .colors
            .as_ref()
            .and_then(|c| c.get(i).copied().flatten())
            .unwrap_or(s.fill);
        let dim = dimmed.binary_search(&i).is_ok();
        let key = ([fill.r, fill.g, fill.b, fill.a], size.to_bits(), dim);
        let g = *index.entry(key).or_insert_with(|| {
            let edge = if s.edge == s.fill { fill } else { s.edge };
            let tint = |c: novaplot_core::Color| if dim { c.with_alpha(c.a / 3) } else { c };
            groups.push((
                Symbol {
                    fill: tint(fill),
                    edge: tint(edge),
                    size,
                    ..s.clone()
                },
                Vec::new(),
            ));
            groups.len() - 1
        });
        groups[g].1.push(p);
    }
    for (symbol, pts) in &groups {
        draw_symbols(out, pts.iter().copied(), symbol, id);
    }
}

/// Draws a symbol at each point: one fill and one outline primitive for all of them.
pub(super) fn draw_symbols(
    out: &mut Vec<Primitive>,
    pts: impl Iterator<Item = Point>,
    s: &Symbol,
    id: ObjectId,
) {
    if !s.visible || s.size <= 0.0 {
        return;
    }
    let r = s.size / 2.0;
    let mut area = BezPath::new();
    let mut strokes = BezPath::new();
    // The outline around the origin, moved to each point (same coordinates as building the
    // shape at the point, since `p + (0 + d) == p + d`).
    let poly = |pts: &[(f64, f64)]| -> Vec<PathEl> {
        let mut path = polyline(&pts.iter().map(|&v| Point::from(v)).collect::<Vec<_>>());
        path.close_path();
        path.into_elements()
    };
    let template = match s.shape {
        SymbolShape::Circle => Circle::new(Point::ZERO, r).path_elements(0.05).collect(),
        SymbolShape::Square => {
            let h = r * 0.886;
            poly(&[(-h, -h), (h, -h), (h, h), (-h, h)])
        }
        SymbolShape::Triangle => poly(&[(0.0, -r * 1.15), (r, r * 0.6), (-r, r * 0.6)]),
        SymbolShape::Diamond => poly(&[(0.0, -r * 1.2), (r, 0.0), (0.0, r * 1.2), (-r, 0.0)]),
        SymbolShape::Cross | SymbolShape::Plus => Vec::new(),
    };
    let arms = if s.shape == SymbolShape::Cross {
        let d = r * 0.8;
        [(d, d), (d, -d)]
    } else {
        [(r, 0.0), (0.0, r)]
    };
    for p in pts {
        if template.is_empty() {
            for (dx, dy) in arms {
                strokes.move_to(p - (dx, dy));
                strokes.line_to(p + (dx, dy));
            }
            continue;
        }
        let at = |q: Point| p + q.to_vec2();
        for el in &template {
            area.push(match *el {
                PathEl::MoveTo(a) => PathEl::MoveTo(at(a)),
                PathEl::LineTo(a) => PathEl::LineTo(at(a)),
                PathEl::QuadTo(a, b) => PathEl::QuadTo(at(a), at(b)),
                PathEl::CurveTo(a, b, c) => PathEl::CurveTo(at(a), at(b), at(c)),
                PathEl::ClosePath => PathEl::ClosePath,
            });
        }
    }
    let crosses = matches!(s.shape, SymbolShape::Cross | SymbolShape::Plus);
    if crosses {
        if s.edge.a > 0 && !strokes.elements().is_empty() {
            out.push(
                StrokePath::new(strokes, Stroke::new(s.edge_width.max(0.75)), color(s.edge))
                    .with_id(id)
                    .into(),
            );
        }
        return;
    }
    push_fill(out, area.clone(), s.fill, id);
    if s.edge_width > 0.0 && s.edge.a > 0 && !area.elements().is_empty() {
        out.push(
            StrokePath::new(area, Stroke::new(s.edge_width), color(s.edge))
                .with_id(id)
                .into(),
        );
    }
}

/// Min/max decimation per column of width `column_width` (points) for polylines with far more
/// points than columns: keeps the first, lowest, highest and last point of every column, so
/// the drawn envelope is identical to drawing all points. Runs with non-monotonic X are
/// returned unchanged.
pub fn decimate(run: &[Point], column_width: f64) -> Vec<Point> {
    decimate_by(run, column_width, |p| p)
}

fn decimate_by<T: Copy>(run: &[T], column_width: f64, point: impl Fn(T) -> Point) -> Vec<T> {
    if run.len() < 8 || !(column_width > 0.0 && column_width.is_finite()) {
        return run.to_vec();
    }
    let col = |p: &T| (point(*p).x / column_width).floor();
    let span = (col(&run[run.len() - 1]) - col(&run[0])).abs();
    if (run.len() as f64) < 4.0 * (span + 1.0) {
        return run.to_vec();
    }
    // One pass for both directions.
    let (mut up, mut down) = (true, true);
    for w in run.windows(2) {
        up &= point(w[1]).x >= point(w[0]).x;
        down &= point(w[1]).x <= point(w[0]).x;
    }
    if !(up || down) {
        return run.to_vec();
    }
    let mut out = Vec::with_capacity(4 * (span as usize + 2));
    let mut i = 0;
    while i < run.len() {
        let c = col(&run[i]);
        let start = i;
        let (mut lo, mut hi) = (i, i);
        let (mut lo_y, mut hi_y) = (point(run[i]).y, point(run[i]).y);
        while i < run.len() && col(&run[i]) == c {
            // Selects instead of branches: noisy data makes these unpredictable.
            let y = point(run[i]).y;
            let below = y < lo_y;
            lo = if below { i } else { lo };
            lo_y = if below { y } else { lo_y };
            let above = y > hi_y;
            hi = if above { i } else { hi };
            hi_y = if above { y } else { hi_y };
            i += 1;
        }
        let mut idx = [start, lo, hi, i - 1];
        idx.sort_unstable();
        let mut last = usize::MAX;
        for j in idx {
            if j != last {
                out.push(run[j]);
                last = j;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The outline of one symbol built at its point (the former per-point construction).
    fn symbol_at(p: Point, shape: SymbolShape, r: f64) -> BezPath {
        let poly = |pts: &[(f64, f64)]| -> BezPath {
            let mut path = polyline(&pts.iter().map(|(x, y)| p + (*x, *y)).collect::<Vec<_>>());
            path.close_path();
            path
        };
        match shape {
            SymbolShape::Circle => Circle::new(p, r).to_path(0.05),
            SymbolShape::Square => {
                let h = r * 0.886;
                poly(&[(-h, -h), (h, -h), (h, h), (-h, h)])
            }
            SymbolShape::Triangle => poly(&[(0.0, -r * 1.15), (r, r * 0.6), (-r, r * 0.6)]),
            SymbolShape::Diamond => poly(&[(0.0, -r * 1.2), (r, 0.0), (0.0, r * 1.2), (-r, 0.0)]),
            _ => unreachable!(),
        }
    }

    #[test]
    fn symbol_template_matches_per_point_outlines() {
        let pts: Vec<Point> = (0..50)
            .map(|i| Point::new(f64::from(i) * 3.7 + 0.123, 400.0 - f64::from(i * i) * 0.31))
            .collect();
        for shape in [
            SymbolShape::Circle,
            SymbolShape::Square,
            SymbolShape::Triangle,
            SymbolShape::Diamond,
        ] {
            let s = Symbol {
                shape,
                size: 7.3,
                ..Symbol::default()
            };
            let mut out = Vec::new();
            draw_symbols(&mut out, pts.iter().copied(), &s, ObjectId(0));
            let mut expected = BezPath::new();
            for p in &pts {
                expected.extend(
                    symbol_at(*p, shape, s.size / 2.0)
                        .elements()
                        .iter()
                        .copied(),
                );
            }
            let Some(Primitive::FillPath(fill)) = out.first() else {
                panic!("{shape:?}: no fill");
            };
            assert_eq!(fill.path, expected, "{shape:?}");
        }
    }

    #[test]
    fn culling_keeps_points_inside_and_their_neighbours() {
        let view = Rect::new(10.0, 0.0, 20.0, 100.0);
        let mut run: Vec<Point> = (0..30).map(|i| Point::new(f64::from(i), 50.0)).collect();
        run.extend([Point::new(30.0, 150.0), Point::new(31.0, 160.0)]);
        let mut culled = run.clone();
        cull_outside(&mut culled, view, |p| p);
        let x: Vec<f64> = culled.iter().map(|p| p.x).collect();
        // Left stretch 0…9 → 0 and 9; 10…20 inside; right stretch 21…31 → 21 and 31.
        let mut expected = vec![0.0, 9.0];
        expected.extend((10..=20).map(f64::from));
        expected.extend([21.0, 31.0]);
        assert_eq!(x, expected);
        // A stretch changing sides (left → below) keeps the turning point.
        let mut zig = vec![
            Point::new(5.0, 50.0),
            Point::new(5.0, 150.0),
            Point::new(15.0, 150.0),
            Point::new(15.0, 50.0),
        ];
        cull_outside(&mut zig, view, |p| p);
        assert_eq!(zig.len(), 4);
        let mut short = vec![Point::new(-5.0, 50.0)];
        cull_outside(&mut short, view, |p| p);
        assert_eq!(short.len(), 1);
    }

    #[test]
    fn decimation_keeps_envelope() {
        let run: Vec<Point> = (0..10_000)
            .map(|i| Point::new(f64::from(i) / 100.0, f64::from((i * 7919) % 1000)))
            .collect();
        let d = decimate(&run, 1.0);
        assert!(d.len() <= 4 * 101, "{}", d.len());
        let ext = |pts: &[Point]| {
            pts.iter()
                .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)))
        };
        assert_eq!(ext(&run), ext(&d));
        assert_eq!(d.first(), run.first());
        assert_eq!(d.last(), run.last());
        let short = vec![Point::new(0.0, 0.0), Point::new(5.0, 1.0)];
        assert_eq!(decimate(&short, 1.0), short);
        let back: Vec<Point> = run.iter().rev().copied().collect();
        assert_eq!(ext(&decimate(&back, 1.0)), ext(&run));
    }
}
