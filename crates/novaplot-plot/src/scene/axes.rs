//! Layers: ranges, grids, axes with ticks, tick labels and titles.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape, Stroke, Vec2};
use novaplot_render::{Group, ObjectId, Primitive, StrokePath};
use novaplot_text::Anchor;

use super::{Builder, LayerGeometry, color, draw_text, push_fill, push_line};
use crate::CustomScale;
use crate::axis::{
    Axes, Axis, AxisBreak, AxisSide, BreakMarks, NumberFormat, Scale, TickDirection, Ticks,
};
use crate::dates::DateFormatter;
use crate::graph::{BarLayout, Graph, Layer, Plot, PlotKind, PlotRole, ReferenceAxis};
use crate::ticks::{TickFormatter, TickSet, auto_range_with, regular_axis_ticks, si_unit_scale};

/// Maps data values along one axis to page coordinates (points).
///
/// With [breaks](AxisMap::breaks) the mapping is piecewise: each part of the range between
/// breaks gets its own stretch of the axis, and the left-out values of a break map linearly
/// into its gap, so the mapping stays continuous and invertible (picking, panning and zooming
/// work across breaks). Drawing hides what falls into a gap.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisMap {
    /// Lower end of the range in data units.
    pub lo: f64,
    /// Upper end of the range in data units.
    pub hi: f64,
    /// Scale type actually used (date/time for date columns, linear for category axes).
    pub scale: Scale,
    /// Linear threshold of a [`Scale::SymLog`] axis.
    pub threshold: f64,
    /// Range drawn from high to low.
    pub reverse: bool,
    /// Page coordinate of `lo` (before reversing).
    pub a: f64,
    /// Page coordinate of `hi` (before reversing).
    pub b: f64,
    /// Active breaks, sorted, inside the range (see [`AxisMap::with_breaks`]).
    pub breaks: Vec<MapBreak>,
    /// Formulas of a [`Scale::Custom`] axis (`None`: the scale's own mapping).
    pub custom: Option<Arc<CustomScale>>,
}

/// A break of an [`AxisMap`]: data values `from..to` go into the gap `u0..u1`, where `u` is
/// the fraction of the axis length from the start of the range (before reversing).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapBreak {
    /// Start of the left-out range in data units.
    pub from: f64,
    /// End of the left-out range in data units.
    pub to: f64,
    /// Start of the gap as a fraction of the axis length.
    pub u0: f64,
    /// End of the gap as a fraction of the axis length.
    pub u1: f64,
    /// Marks drawn on the axis lines at the gap.
    pub marks: BreakMarks,
    /// Size of the marks in points.
    pub mark_size: f64,
}

impl AxisMap {
    /// A mapping of `lo..hi` onto page coordinates `a..b` without breaks.
    pub fn new(lo: f64, hi: f64, scale: Scale, a: f64, b: f64) -> Self {
        Self {
            lo,
            hi,
            scale,
            threshold: 1.0,
            reverse: false,
            a,
            b,
            breaks: Vec::new(),
            custom: None,
        }
    }

    /// This mapping with the visible breaks of `breaks` that fit: inside the range, valid for
    /// the scale, not overlapping each other, and with the gaps in increasing order along the
    /// axis. Others are ignored.
    pub fn with_breaks(mut self, breaks: &[AxisBreak]) -> Self {
        self.breaks.clear();
        let len = (self.b - self.a).abs();
        if len.is_nan() || len <= 0.0 {
            return self;
        }
        let mut list: Vec<&AxisBreak> = breaks
            .iter()
            .filter(|b| b.visible && b.from.is_finite() && b.to.is_finite())
            .collect();
        list.sort_by(|a, b| a.from.min(a.to).total_cmp(&b.from.min(b.to)));
        let (mut last_w, mut last_u) = (0.0, 0.0);
        for b in list {
            let (from, to) = (b.from.min(b.to), b.from.max(b.to));
            let (w0, w1) = (self.w(from), self.w(to));
            let half = b.gap.max(0.0) / len / 2.0;
            let p = b.position / 100.0;
            let (u0, u1) = (p - half, p + half);
            if w0 > last_w && w1 > w0 && w1 < 1.0 && u0 > last_u && u1 < 1.0 && u1 >= u0 {
                self.breaks.push(MapBreak {
                    from,
                    to,
                    u0,
                    u1,
                    marks: b.marks,
                    mark_size: b.mark_size,
                });
                (last_w, last_u) = (w1, u1);
            }
        }
        self
    }

    fn forward(&self, v: f64) -> f64 {
        match &self.custom {
            Some(c) => c.forward(v),
            None => self.scale.forward_with(v, self.threshold),
        }
    }

    fn inverse(&self, t: f64) -> f64 {
        match &self.custom {
            Some(c) => c.inverse(t),
            None => self.scale.inverse_with(t, self.threshold),
        }
    }

    /// `true` if `v` is a valid value for the scale (e.g. positive for log).
    pub fn is_valid(&self, v: f64) -> bool {
        match &self.custom {
            Some(c) => c.is_valid(v),
            None => self.scale.is_valid(v),
        }
    }

    fn t_range(&self) -> (f64, f64) {
        (self.forward(self.lo), self.forward(self.hi))
    }

    /// Position of `v` in the transformed range: 0 at `lo`, 1 at `hi`.
    fn w(&self, v: f64) -> f64 {
        let (t0, t1) = self.t_range();
        fraction(self.forward(v), t0, t1)
    }

    /// Knots `(w, u)` of the piecewise mapping (only used with breaks).
    fn knots(&self) -> Vec<(f64, f64)> {
        let mut k = Vec::with_capacity(2 * self.breaks.len() + 2);
        k.push((0.0, 0.0));
        for b in &self.breaks {
            k.push((self.w(b.from), b.u0));
            k.push((self.w(b.to), b.u1));
        }
        k.push((1.0, 1.0));
        k
    }

    /// Fraction of the axis length (before reversing) of transformed position `w`.
    fn w_to_u(&self, w: f64) -> f64 {
        if self.breaks.is_empty() {
            return w;
        }
        interpolate(&self.knots(), w, false)
    }

    fn u_to_w(&self, u: f64) -> f64 {
        if self.breaks.is_empty() {
            return u;
        }
        interpolate(&self.knots(), u, true)
    }

    /// Page coordinate of data value `v` (NaN if `v` is invalid for the scale).
    pub fn to_pt(&self, v: f64) -> f64 {
        let mut u = self.w_to_u(self.w(v));
        if self.reverse {
            u = 1.0 - u;
        }
        self.a + u * (self.b - self.a)
    }

    /// [`AxisMap::to_pt`] with the range transform and break knots computed once, for mapping
    /// many values. Gives bit-identical results.
    pub(super) fn mapper(&self) -> PtMapper<'_> {
        let (t0, t1) = self.t_range();
        PtMapper {
            map: self,
            t0,
            t1,
            knots: if self.breaks.is_empty() {
                Vec::new()
            } else {
                self.knots()
            },
        }
    }

    /// Data value at page coordinate `p` (inverse of [`AxisMap::to_pt`]).
    pub fn from_pt(&self, p: f64) -> f64 {
        let (t0, t1) = self.t_range();
        let mut u = (p - self.a) / (self.b - self.a);
        if self.reverse {
            u = 1.0 - u;
        }
        self.inverse(lerp(t0, t1, self.u_to_w(u)))
    }

    /// `true` if `v` lies within the range (with a tiny tolerance).
    pub fn contains(&self, v: f64) -> bool {
        let (lo, hi) = (self.lo.min(self.hi), self.lo.max(self.hi));
        v >= lo - (hi - lo) * 1e-9 && v <= hi + (hi - lo) * 1e-9
    }

    /// `true` if `v` lies strictly inside the left-out range of a break.
    pub fn in_break(&self, v: f64) -> bool {
        self.breaks.iter().any(|b| v > b.from && v < b.to)
    }

    /// `true` if `v` is drawn: inside the range and not left out by a break.
    pub fn shows(&self, v: f64) -> bool {
        self.contains(v) && !self.in_break(v)
    }

    /// The gaps of the breaks in page coordinates, as `(start, end)` with start < end, in
    /// increasing page order.
    pub fn gaps(&self) -> Vec<(f64, f64)> {
        self.gap_marks()
            .into_iter()
            .map(|(p, q, _)| (p, q))
            .collect()
    }

    /// Like [`AxisMap::gaps`], with the break of each gap.
    fn gap_marks(&self) -> Vec<(f64, f64, MapBreak)> {
        let at = |u: f64| self.a + (if self.reverse { 1.0 - u } else { u }) * (self.b - self.a);
        let mut g: Vec<(f64, f64, MapBreak)> = self
            .breaks
            .iter()
            .map(|b| {
                let (p, q) = (at(b.u0), at(b.u1));
                (p.min(q), p.max(q), *b)
            })
            .collect();
        g.sort_by(|a, b| a.0.total_cmp(&b.0));
        g
    }

    /// The parts of the range between breaks, in data units, each with its length in points.
    pub fn segments(&self) -> Vec<(f64, f64, f64)> {
        let len = (self.b - self.a).abs();
        let mut out = Vec::with_capacity(self.breaks.len() + 1);
        let (mut v0, mut u0) = (self.lo, 0.0);
        for b in &self.breaks {
            out.push((v0, b.from, (b.u0 - u0) * len));
            (v0, u0) = (b.to, b.u1);
        }
        out.push((v0, self.hi, (1.0 - u0) * len));
        out
    }

    /// Range after moving the content by `delta` points (panning).
    pub fn panned(&self, delta: f64) -> (f64, f64) {
        if !self.breaks.is_empty() {
            let at = |v: f64| self.from_pt(self.to_pt(v) - delta);
            return (at(self.lo), at(self.hi));
        }
        let (t0, t1) = self.t_range();
        let mut du = delta / (self.b - self.a);
        if self.reverse {
            du = -du;
        }
        (
            self.inverse(lerp(t0, t1, -du)),
            self.inverse(lerp(t0, t1, 1.0 - du)),
        )
    }

    /// Range after zooming by `factor` (< 1 = zoom in) around page coordinate `at`.
    pub fn zoomed(&self, factor: f64, at: f64) -> (f64, f64) {
        if !self.breaks.is_empty() {
            let to = |v: f64| self.from_pt(at + (self.to_pt(v) - at) * factor);
            return (to(self.lo), to(self.hi));
        }
        let (t0, t1) = self.t_range();
        let mut u = (at - self.a) / (self.b - self.a);
        if self.reverse {
            u = 1.0 - u;
        }
        (
            self.inverse(lerp(t0, t1, u + (0.0 - u) * factor)),
            self.inverse(lerp(t0, t1, u + (1.0 - u) * factor)),
        )
    }
}

/// Position of `t` between `t0` (0) and `t1` (1). Computed on halved values where the span
/// overflows (e.g. ±f64::MAX), so huge ranges do not collapse onto one end.
#[inline]
fn fraction(t: f64, t0: f64, t1: f64) -> f64 {
    let (num, den) = (t - t0, t1 - t0);
    if den.is_finite() && num.is_finite() {
        num / den
    } else {
        (t / 2.0 - t0 / 2.0) / (t1 / 2.0 - t0 / 2.0)
    }
}

/// The value at fraction `u` from `t0` to `t1` (inverse of [`fraction`]), without overflowing
/// for huge spans.
fn lerp(t0: f64, t1: f64, u: f64) -> f64 {
    let v = t0 + u * (t1 - t0);
    if v.is_finite() || !(t0.is_finite() && t1.is_finite()) {
        v
    } else {
        2.0 * (t0 / 2.0 + u * (t1 / 2.0 - t0 / 2.0))
    }
}

/// An [`AxisMap`] prepared for mapping many values (see [`AxisMap::mapper`]).
pub(super) struct PtMapper<'a> {
    map: &'a AxisMap,
    t0: f64,
    t1: f64,
    /// Knots of the piecewise mapping; empty without breaks.
    knots: Vec<(f64, f64)>,
}

impl PtMapper<'_> {
    /// Same as [`AxisMap::to_pt`].
    #[inline]
    pub fn to_pt(&self, v: f64) -> f64 {
        let m = self.map;
        let w = fraction(m.forward(v), self.t0, self.t1);
        let mut u = if self.knots.is_empty() {
            w
        } else {
            interpolate(&self.knots, w, false)
        };
        if m.reverse {
            u = 1.0 - u;
        }
        m.a + u * (m.b - m.a)
    }
}

/// Piecewise linear interpolation through `knots` (increasing in both coordinates), extended
/// beyond the ends by the first and last piece. `inverse` swaps the coordinates.
fn interpolate(knots: &[(f64, f64)], x: f64, inverse: bool) -> f64 {
    let get = |i: usize| {
        let (a, b) = knots[i];
        if inverse { (b, a) } else { (a, b) }
    };
    let mut i = 0;
    while i + 2 < knots.len() && x > get(i + 1).0 {
        i += 1;
    }
    let ((x0, y0), (x1, y1)) = (get(i), get(i + 1));
    if x1 == x0 {
        y0
    } else {
        y0 + (x - x0) * (y1 - y0) / (x1 - x0)
    }
}

/// Data of one visible plot: index in the layer, plot, X and Y values (same length), error
/// and label columns, and its place among the layer's column plots.
pub(super) struct PlotData<'a> {
    pub index: usize,
    pub plot: &'a Plot,
    pub x: Arc<[f64]>,
    pub y: Arc<[f64]>,
    pub len: usize,
    /// Plus and minus Y errors (equal for symmetric errors), if error bars are active.
    pub ey: Option<PlusMinus>,
    /// X errors, if set.
    pub ex: Option<Arc<[f64]>>,
    /// Label texts from a label column.
    pub label_texts: Option<Arc<[String]>>,
    /// Place among the layer's column plots.
    pub bar: BarSlot,
    /// The X values are category positions from a text X column.
    pub x_category: bool,
    /// Geometry of a statistical plot (histogram, box, …), drawn instead of the points.
    pub stat: Option<super::stat::StatGeom>,
    /// Symbol colour of each point from the colour column (`None` entries: the plot colour).
    pub colors: Option<Vec<Option<novaplot_core::Color>>>,
    /// Symbol size of each point from the size column (`None` entries are not drawn).
    pub sizes: Option<Vec<Option<f64>>>,
    /// Grid of a heatmap or contour plot, drawn instead of the points.
    pub field: Option<super::contour::FieldData>,
    /// Open, high and low values of an OHLC or candlestick plot (Y is the close).
    pub stock: Option<super::stock::StockData>,
    /// Vectors of a vector field or streamline plot, drawn instead of the points.
    pub vector: Option<super::vector::VectorData>,
    /// Bins of a 2D histogram or hexbin plot, drawn instead of the points.
    pub bins: Option<super::bins2d::BinData>,
    /// Geometry of a Pareto, Bland–Altman, forest or raincloud plot, drawn instead of the
    /// points.
    pub chart: Option<super::stat_charts::ChartGeom>,
}

/// Plus and minus error values.
pub(super) type PlusMinus = (Arc<[f64]>, Arc<[f64]>);

/// Where a column plot's bars go when several column plots share a layer.
#[derive(Debug, Clone, Default)]
pub(super) struct BarSlot {
    /// Position in the group of side-by-side plots, and the group size.
    pub k: usize,
    pub n: usize,
    /// Gap between groups as a fraction of the spacing between points.
    pub gap: f64,
    /// For stacked columns: the bottom of each bar in data units.
    pub base: Option<Vec<f64>>,
    /// Spacing between points in points shared by all grouped or stacked column plots, so
    /// their bars have one width even where a plot has few points (`None`: the plot's own).
    pub spacing: Option<f64>,
}

impl PlotData<'_> {
    /// Top of the drawn value at `i` (stacked columns sit on their base).
    pub fn top(&self, i: usize) -> f64 {
        match &self.bar.base {
            Some(b) => b[i] + self.y[i],
            None => self.y[i],
        }
    }
}

pub(super) fn plot_data<'a>(b: &Builder, index: usize, plot: &'a Plot) -> PlotData<'a> {
    // Every role may come from its own sheet; rows are paired by index and the shorter of
    // X and Y sets the number of points.
    let get = |role: PlotRole| {
        b.data
            .values(plot.sheet_of(role), plot.column_of(role))
            .unwrap_or_else(|| Arc::from([]))
    };
    let (x, y) = (get(PlotRole::X), get(PlotRole::Y));
    let len = x.len().min(y.len());
    let e = &plot.errors;
    let column = |role: PlotRole| {
        (!plot.column_of(role).is_empty())
            .then(|| get(role))
            .filter(|v| !v.is_empty())
    };
    let ey = (e.visible)
        .then(|| column(PlotRole::YError))
        .flatten()
        .map(|plus| {
            let minus = column(PlotRole::YMinusError).unwrap_or_else(|| plus.clone());
            (plus, minus)
        });
    let ex = (e.visible).then(|| column(PlotRole::XError)).flatten();
    let label_sheet = plot.sheet_of(PlotRole::Label);
    let label_texts = (plot.labels.visible && !plot.labels.column.is_empty())
        .then(|| {
            b.data.texts(label_sheet, &plot.labels.column).or_else(|| {
                b.data.values(label_sheet, &plot.labels.column).map(|v| {
                    v.iter()
                        .map(|x| format_sig(*x, plot.labels.digits))
                        .collect::<Vec<_>>()
                        .into()
                })
            })
        })
        .flatten();
    // Modifier columns come from the Y sheet; rows beyond their end count as missing.
    let m = &plot.modifiers;
    let modifier = |column: &str| b.data.values(&plot.source, column);
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    let colors = plot
        .color_mapped()
        .then(|| modifier(&m.color_column))
        .flatten()
        .map(|v| {
            let range = m.color_range(&v);
            (0..len)
                .map(|i| range.and_then(|r| m.color_of(at(&v, i), r)))
                .collect()
        });
    let sizes = plot
        .size_mapped()
        .then(|| modifier(&m.size_column))
        .flatten()
        .map(|v| {
            let range = crate::graph::Modifiers::size_range(&v);
            (0..len)
                .map(|i| range.and_then(|r| m.size_of(at(&v, i), r)))
                .collect()
        });
    // The Z column of heatmaps and contours comes from the Y sheet as well.
    let source_column = |c: &str| {
        (!c.is_empty())
            .then(|| b.data.values(&plot.source, c))
            .flatten()
    };
    let kde = (plot.kind == PlotKind::Kde2D)
        .then(|| super::stat_charts::kde_field(plot, &x[..len], &y[..len]));
    let field = kde.or_else(|| {
        plot.kind.is_field().then(|| {
            let z = source_column(&plot.z_column);
            if plot.kind == PlotKind::Image {
                let [u, v] = plot.uv_columns().map(source_column);
                let uv = [u.as_deref(), v.as_deref()];
                super::image::field_data(plot, &x[..len], &y[..len], z.as_deref(), uv)
            } else {
                super::contour::FieldData::new(plot, &x[..len], &y[..len], z.as_deref())
            }
        })
    });
    // So do the U and V columns of vector and streamline plots.
    let vector = plot.kind.is_vector().then(|| {
        let [u, v] = plot
            .uv_columns()
            .map(|c| source_column(c).unwrap_or_else(|| Arc::from([])));
        super::vector::VectorData::new(plot, &x[..len], &y[..len], u, v)
    });
    // So do the open, high and low columns of stock plots.
    let stock = plot.kind.is_stock().then(|| {
        let col = |c: &str| {
            (!c.is_empty())
                .then(|| b.data.values(&plot.source, c))
                .flatten()
                .unwrap_or_else(|| Arc::from([]))
        };
        let [o, h, l] = plot.stock_columns();
        super::stock::StockData {
            open: col(o),
            high: col(h),
            low: col(l),
        }
    });
    let bins = plot
        .kind
        .is_binned()
        .then(|| super::bins2d::BinData::new(plot, &x[..len], &y[..len]));
    PlotData {
        index,
        plot,
        x,
        y,
        len,
        ey,
        ex,
        label_texts,
        bar: BarSlot {
            n: 1,
            ..BarSlot::default()
        },
        x_category: false,
        stat: None,
        colors,
        sizes,
        field,
        stock,
        vector,
        bins,
        chart: None,
    }
}

/// `x` with `digits` significant digits, without trailing zeros.
pub(super) fn format_sig(x: f64, digits: i64) -> String {
    if !x.is_finite() {
        return String::new();
    }
    if x == 0.0 {
        return "0".into();
    }
    let digits = digits.clamp(1, 15) as i32;
    let mag = x.abs().log10().floor() as i32;
    if !(-4..=9).contains(&mag) {
        return format!("{:.*e}", (digits - 1).max(0) as usize, x);
    }
    let decimals = (digits - 1 - mag).max(0) as usize;
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// Assigns side-by-side slots or stack bases to the column plots of a layer.
fn layout_bars(data: &mut [PlotData], layout: BarLayout, gap: f64) {
    let cols: Vec<usize> = (0..data.len())
        .filter(|&i| data[i].plot.kind == PlotKind::Column)
        .collect();
    let n = cols.len();
    if n < 2 {
        return;
    }
    match layout {
        BarLayout::Overlap => {}
        BarLayout::Grouped => {
            for (k, &i) in cols.iter().enumerate() {
                data[i].bar = BarSlot {
                    k,
                    n,
                    gap: gap / 100.0,
                    base: None,
                    spacing: None,
                };
            }
        }
        BarLayout::Stacked => {
            // Stack by row: positive values on the positive stack, negative on the negative.
            let rows = cols.iter().map(|&i| data[i].len).max().unwrap_or(0);
            let (mut pos, mut neg) = (vec![0.0; rows], vec![0.0; rows]);
            for &i in &cols {
                let d = &data[i];
                let base: Vec<f64> = (0..d.len)
                    .map(|r| {
                        let v = d.y[r];
                        if !v.is_finite() {
                            0.0
                        } else if v >= 0.0 {
                            let b = pos[r];
                            pos[r] += v;
                            b
                        } else {
                            let b = neg[r];
                            neg[r] += v;
                            b
                        }
                    })
                    .collect();
                data[i].bar.base = Some(base);
            }
        }
    }
}

/// Replaces the X values of plots whose X column holds texts by category positions 1, 2, …
/// (categories numbered in order of first appearance over all plots). Returns the category
/// names, or `None` if no plot has a text X column.
fn categorize_x(b: &Builder, data: &mut [PlotData]) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut any = false;
    for d in data.iter_mut() {
        // Histograms, QQ and ECDF plots ignore X; heatmaps and contours need numbers. Pareto
        // and forest plots order their categories themselves.
        let k = d.plot.kind;
        if (k.is_statistical() && !k.is_grouped())
            || k.is_field()
            || k.is_vector()
            || k.is_binned()
            || k.is_chart()
            || k == PlotKind::Kde2D
        {
            continue;
        }
        let Some(texts) = b.data.texts(d.plot.x_sheet(), &d.plot.x_column) else {
            continue;
        };
        any = true;
        d.x_category = true;
        let x: Vec<f64> = texts
            .iter()
            .map(|t| {
                let t = t.trim();
                if t.is_empty() {
                    return f64::NAN;
                }
                let i = *index.entry(t.to_owned()).or_insert_with(|| {
                    names.push(t.to_owned());
                    names.len() - 1
                });
                (i + 1) as f64
            })
            .collect();
        d.len = x.len().min(d.y.len());
        d.x = x.into();
    }
    any.then_some(names)
}

/// The scale used for drawing: date/time for linear axes showing only date/time columns.
fn effective_scale(b: &Builder, axis: &Axis, data: &[PlotData], horizontal: bool) -> Scale {
    let all_dates = !data.is_empty()
        && data.iter().all(|d| {
            axis_column(d.plot, horizontal)
                .is_some_and(|(sheet, col)| b.data.is_datetime(sheet, col))
        });
    if axis.scale == Scale::Linear && axis.labels.format == NumberFormat::Auto && all_dates {
        Scale::DateTime
    } else {
        axis.scale
    }
}

/// The (sheet, column) whose values a plot shows along the horizontal or the vertical axis;
/// `None` where the axis shows derived values (histogram counts, theoretical quantiles, …).
fn axis_column(p: &Plot, horizontal: bool) -> Option<(&str, &str)> {
    let role = match (p.kind, horizontal) {
        (PlotKind::Histogram | PlotKind::Ecdf | PlotKind::Ridgeline, true) => PlotRole::Y,
        (PlotKind::Forest, true) => PlotRole::Y,
        (PlotKind::Raincloud, true) if p.chart.horizontal => PlotRole::Y,
        (PlotKind::Histogram | PlotKind::Ecdf | PlotKind::Ridgeline | PlotKind::Forest, false)
        | (PlotKind::Qq | PlotKind::Raincloud, true)
        | (PlotKind::BlandAltman, _) => return None,
        (_, true) => PlotRole::X,
        (_, false) => PlotRole::Y,
    };
    Some((p.sheet_of(role), p.column_of(role)))
}

/// The mapping of an axis before its range is known (range 0…1): scale, threshold,
/// direction and, for a custom scale, the compiled formulas (invalid formulas: linear).
fn proto_map(axis: &Axis, scale: Scale, a: f64, b: f64) -> AxisMap {
    let custom = if scale == Scale::Custom {
        axis.custom_scale().and_then(Result::ok).map(Arc::new)
    } else {
        None
    };
    let scale = match (scale, &custom) {
        (Scale::Custom, None) => Scale::Linear,
        (s, _) => s,
    };
    AxisMap {
        threshold: axis.linear_threshold,
        reverse: axis.reverse,
        custom,
        ..AxisMap::new(0.0, 1.0, scale, a, b)
    }
}

/// Smallest and largest of the added values accepted by `valid`.
struct Extent<F> {
    valid: F,
    /// Every finite value is valid (`valid` need not be called).
    finite_only: bool,
    range: Option<(f64, f64)>,
}

impl<F: Fn(f64) -> bool> Extent<F> {
    /// Extent of the values valid for `map`.
    fn new(map: &AxisMap, valid: F) -> Self {
        let finite_only =
            map.custom.is_none() && matches!(map.scale, Scale::Linear | Scale::DateTime);
        Self {
            valid,
            finite_only,
            range: None,
        }
    }

    #[inline]
    fn add(&mut self, v: f64) {
        if v.is_finite() && (self.valid)(v) {
            self.range = Some(match self.range {
                None => (v, v),
                Some((lo, hi)) => (lo.min(v), hi.max(v)),
            });
        }
    }

    /// Same as calling [`Extent::add`] with each value and, if `plus_zero`, also with
    /// `v + 0.0` (which differs from `v` only for -0.0).
    ///
    /// Uses independent accumulators. Minimum and maximum of a set do not depend on the order,
    /// except for the sign of a zero result when -0.0 occurs, so that case is redone in order.
    fn add_all(&mut self, values: &[f64], plus_zero: bool) {
        const LANES: usize = 4;
        let (mut lo, mut hi) = ([f64::INFINITY; LANES], [f64::NEG_INFINITY; LANES]);
        let (chunks, rest) = values.as_chunks::<LANES>();
        // Whether -0.0 occurs: only then can the order decide the sign of a zero result.
        let neg_zero = |v: f64| v == 0.0 && v.is_sign_negative();
        let mut any_neg_zero = [false; LANES];
        if self.finite_only {
            // Branch-free, so the compiler can vectorise it.
            for chunk in chunks {
                for k in 0..LANES {
                    let v = chunk[k];
                    let ok = v.is_finite();
                    lo[k] = if ok { lo[k].min(v) } else { lo[k] };
                    hi[k] = if ok { hi[k].max(v) } else { hi[k] };
                    any_neg_zero[k] |= neg_zero(v);
                }
            }
        } else {
            for chunk in chunks {
                for k in 0..LANES {
                    let v = chunk[k];
                    if v.is_finite() && (self.valid)(v) {
                        lo[k] = lo[k].min(v);
                        hi[k] = hi[k].max(v);
                        any_neg_zero[k] |= neg_zero(v);
                    }
                }
            }
        }
        for &v in rest {
            if v.is_finite() && (self.valid)(v) {
                lo[0] = lo[0].min(v);
                hi[0] = hi[0].max(v);
                any_neg_zero[0] |= neg_zero(v);
            }
        }
        let l = lo.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let h = hi.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        if l > h {
            return; // nothing valid
        }
        if (l == 0.0 || h == 0.0) && any_neg_zero.contains(&true) {
            for &v in values {
                self.add(v);
                if plus_zero {
                    self.add(v + 0.0);
                }
            }
            return;
        }
        // Non-zero extremes are unique and zeros are all +0.0, so merging gives the same bits
        // as adding in order.
        self.range = Some(match self.range {
            None => (l, h),
            Some((a, b)) => (a.min(l), b.max(h)),
        });
    }
}

/// Rows of `d` that are drawn as points, when that is not simply every row whose values are
/// valid on their own: a point needs a finite X valid on the X axis (e.g. positive on a log
/// scale) and a finite Y (top of a stacked column) valid on the Y axis. `None` when no row has
/// exactly one valid coordinate, so the extent can be taken over whole columns.
fn paired_rows(d: &PlotData, x: &AxisMap, y: &AxisMap) -> Option<Vec<bool>> {
    let ok = |i: usize| {
        let (xv, yv) = (d.x[i], d.top(i));
        let xo = xv.is_finite() && x.is_valid(xv);
        let yo = yv.is_finite() && y.is_valid(yv);
        (xo, yo)
    };
    (0..d.len).find(|&i| {
        let (a, b) = ok(i);
        a != b
    })?;
    Some(
        (0..d.len)
            .map(|i| {
                let (a, b) = ok(i);
                a && b
            })
            .collect(),
    )
}

/// Range of an axis, low end first, and whether From is larger than To (the axis is then
/// drawn reversed). Invalid ends fall back to the automatic range.
fn axis_range(axis: &Axis, m: &AxisMap, extent: Option<(f64, f64)>) -> (f64, f64, bool) {
    let auto = match &m.custom {
        Some(c) => extent
            .and_then(|e| c.auto_range(e, axis.margin))
            .or_else(|| {
                [(0.0, 1.0), (1.0, 10.0)]
                    .into_iter()
                    .find(|(a, b)| c.is_valid(*a) && c.is_valid(*b))
            })
            .unwrap_or((0.0, 1.0)),
        None => auto_range_with(extent, m.scale, axis.linear_threshold, axis.margin),
    };
    fixed_range(axis, auto, |v| m.is_valid(v))
}

/// Range of a category axis: half a category of room on both sides.
fn category_range(axis: &Axis, n: usize) -> (f64, f64, bool) {
    let auto = (0.5, n.max(1) as f64 + 0.5);
    fixed_range(axis, auto, f64::is_finite)
}

/// From and To of `axis` (where set) over the automatic range `auto`, as in [`axis_range`].
fn fixed_range(axis: &Axis, auto: (f64, f64), valid: impl Fn(f64) -> bool) -> (f64, f64, bool) {
    let lo = axis.min.unwrap_or(auto.0);
    let hi = axis.max.unwrap_or(auto.1);
    if !(valid(lo) && valid(hi)) {
        (auto.0, auto.1, false)
    } else if lo < hi {
        (lo, hi, false)
    } else if lo > hi && axis.has_fixed_range() {
        (hi, lo, true)
    } else {
        (auto.0, auto.1, false)
    }
}

fn ticks_for(
    axis: &Axis,
    m: &AxisMap,
    len_pt: f64,
    horizontal: bool,
    categories: Option<&[String]>,
    unit_factor: f64,
) -> TickSet {
    let spacing = match (horizontal, m.scale) {
        (true, Scale::DateTime) => 80.0,
        (true, _) => 55.0,
        (false, _) => 40.0,
    };
    let target = (len_pt / spacing).round().clamp(2.0, 10.0) as usize;
    let minor_count = axis.minor_count.max(0) as usize;
    if let Some(mut ticks) =
        crate::ticks::explicit_ticks(&axis.tick_values, m.lo, m.hi, minor_count)
    {
        let visible = |v: &f64| m.shows(*v) && m.is_valid(*v);
        ticks.major.retain(visible);
        ticks.minor.retain(visible);
        return ticks;
    }
    if let Some(names) = categories {
        return category_ticks(names.len(), m, axis.major_increment, minor_count, target);
    }
    // In a display unit (e.g. min for a column in s) the ticks fall on round values of
    // that unit.
    let factor = if m.scale == Scale::Linear && m.breaks.is_empty() && unit_factor > 0.0 {
        unit_factor
    } else {
        1.0
    };
    // Formula scales: labels at least about 1.5 label sizes apart (horizontal labels are
    // a few characters wide).
    let size = axis.labels.font.size.max(1.0);
    let min_gap = if horizontal { 3.5 * size } else { 1.5 * size };
    let ticks = |lo: f64, hi: f64, target: usize| match &m.custom {
        Some(c) => {
            let len = (m.to_pt(hi) - m.to_pt(lo)).abs();
            c.ticks_spaced(
                lo,
                hi,
                axis.major_increment,
                minor_count,
                target,
                len,
                min_gap,
            )
        }
        None => regular_axis_ticks(axis, m.scale, m.threshold, (lo, hi), factor, target),
    };
    if m.breaks.is_empty() {
        return ticks(m.lo, m.hi, target);
    }
    // With breaks: ticks per part, each part as dense as its length allows. Of two labels
    // facing each other across a narrow gap, the one before the gap is dropped.
    let mut out = TickSet {
        step: f64::INFINITY,
        ..TickSet::default()
    };
    for (lo, hi, len) in m.segments() {
        let target = (len / spacing).round().clamp(1.0, 10.0) as usize;
        let t = ticks(lo, hi, target);
        if let (Some(&last), Some(&first)) = (out.major.last(), t.major.first())
            && (m.to_pt(first) - m.to_pt(last)).abs() < spacing * 0.4
        {
            out.major.pop();
        }
        out.major.extend(t.major);
        out.minor.extend(t.minor);
        if t.step > 0.0 {
            out.step = out.step.min(t.step);
        }
    }
    if !out.step.is_finite() {
        out.step = 1.0;
    }
    out
}

/// Major ticks on categories 1…n (every k-th when crowded), minor ticks on the boundaries
/// between categories.
fn category_ticks(
    n: usize,
    m: &AxisMap,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    let k = increment
        .map(|s| s.round().max(1.0) as usize)
        .unwrap_or_else(|| n.div_ceil(target.max(1) * 2).max(1));
    let major: Vec<f64> = (1..=n)
        .step_by(k)
        .map(|i| i as f64)
        .filter(|v| m.contains(*v))
        .collect();
    let minor = if minor_count > 0 && k == 1 {
        (0..=n)
            .map(|i| i as f64 + 0.5)
            .filter(|v| m.contains(*v))
            .collect()
    } else {
        Vec::new()
    };
    TickSet {
        major,
        minor,
        step: k as f64,
    }
}

/// Draws the reference lines and bands of a layer (inside the plot area).
fn draw_references(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    layer: &Layer,
    rect: Rect,
    (x, y): (&AxisMap, &AxisMap),
    lp: &ObjectPath,
) {
    for (i, r) in layer.references.iter().enumerate() {
        if !r.visible {
            continue;
        }
        let id = b.id(&lp.child(format!("ref:{i}")));
        let vertical = r.axis == ReferenceAxis::X;
        let map = if vertical { x } else { y };
        let (min_pt, max_pt) = if vertical {
            (rect.x0, rect.x1)
        } else {
            (rect.y0, rect.y1)
        };
        let across = |p0: f64, p1: f64| -> Rect {
            let (p0, p1) = (p0.min(p1), p0.max(p1));
            if vertical {
                Rect::new(p0, rect.y0, p1, rect.y1)
            } else {
                Rect::new(rect.x0, p0, rect.x1, p1)
            }
        };
        if let Some(to) = r.to.filter(|t| t.is_finite())
            && r.fill.visible
        {
            let (p0, p1) = (map.to_pt(r.value), map.to_pt(to));
            if p0.is_finite() && p1.is_finite() {
                let band = across(p0.clamp(min_pt, max_pt), p1.clamp(min_pt, max_pt));
                if band.area() > 0.0 {
                    push_fill(out, band.to_path(0.1), r.fill.color, id);
                }
            }
        }
        let mut path = BezPath::new();
        for v in [Some(r.value), r.to].into_iter().flatten() {
            let p = map.to_pt(v);
            if p.is_finite() && map.shows(v) {
                // Interrupted where the other axis has breaks.
                if vertical {
                    line_across_gaps(&mut path, (rect.y0, rect.y1), &y.gaps(), |q| (p, q));
                } else {
                    line_across_gaps(&mut path, (rect.x0, rect.x1), &x.gaps(), |q| (q, p));
                }
            }
        }
        push_line(out, path, &r.line, Cap::Butt, id);
        let p = map.to_pt(r.value);
        if !r.label.is_empty() && p.is_finite() && (min_pt..=max_pt).contains(&p) {
            let (pos, anchor) = if vertical {
                (Point::new(p + 3.0, rect.y0 + 3.0), Anchor::TopLeft)
            } else {
                (Point::new(rect.x1 - 3.0, p - 2.0), Anchor::BottomRight)
            };
            draw_text(out, pos, anchor, &r.label, &r.font, 0.0, id);
        }
    }
}

/// Plot area of the layer at index `li`: its own position on the page, or the area of the
/// earlier layer it is linked to (`done` holds the geometry of the layers drawn before).
pub(super) fn layer_rect(b: &Builder, layer: &Layer, done: &[LayerGeometry], li: usize) -> Rect {
    let page = b.page;
    match Layer::linked(layer.link_area, li).and_then(|t| done.get(t)) {
        Some(g) => g.rect,
        None => {
            let x0 = page.x0 + page.width() * layer.left / 100.0;
            let y0 = page.y0 + page.height() * layer.top / 100.0;
            Rect::new(
                x0,
                y0,
                x0 + page.width() * layer.width / 100.0,
                y0 + page.height() * layer.height / 100.0,
            )
        }
    }
}

/// Draws one layer: background, grids, data, axes and legend.
/// `done` holds the geometry of the layers drawn before, which links refer to.
pub(super) fn draw_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let page = b.page;
    let linked = |n: i64| Layer::linked(n, li).and_then(|t| done.get(t));
    let mut rect = layer_rect(b, layer, done, li);

    // Waterfall curves coloured from a colour map are drawn from recoloured copies.
    let wf = &layer.waterfall;
    let recolored: Vec<Plot> = if wf.enabled && wf.color_curves {
        (0..layer.plots.len())
            .map(|i| layer.drawn_plot(i))
            .collect()
    } else {
        Vec::new()
    };
    let plots = if recolored.is_empty() {
        &layer.plots[..]
    } else {
        &recolored[..]
    };
    let mut data: Vec<PlotData> = plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible)
        .map(|(i, p)| plot_data(b, i, p))
        .collect();
    // Colour bars take room from the plot area (not from an area shared with another layer).
    let own_area = linked(layer.link_area).is_none();
    let marginal_right = if own_area {
        super::stat_charts::reserve_marginal(&data, &mut rect)
    } else {
        0.0
    };
    let bars = super::colorbar::layout(b, layer, &data, &mut rect, own_area, marginal_right);
    let axes = &layer.axes;
    let mut categories = categorize_x(b, &mut data);
    super::stat::prepare(b.data, &mut data, &mut categories, layer.bar_gap / 100.0);
    // Ridgelines name their ridges on the Y axis, as do forest plots their rows.
    let mut y_categories = super::stat::ridge_names(&data);
    super::stat_charts::prepare(b.data, &mut data, &mut categories, &mut y_categories);
    layout_bars(&mut data, layer.bar_layout, layer.bar_gap);
    let waterfall = super::waterfall::apply(layer, &mut data);
    let x_scale = if categories.is_some() {
        Scale::Linear
    } else if super::stat_charts::wants_log_x(&data) {
        Scale::Log10
    } else {
        effective_scale(b, &axes.bottom, &data, true)
    };
    let x_proto = proto_map(&axes.bottom, x_scale, rect.x0, rect.x1);
    let x_scale = x_proto.scale;
    let y_axis = axes.get(layer.y_side.side());
    let y_scale = effective_scale(b, y_axis, &data, false);
    let y_proto = proto_map(y_axis, y_scale, rect.y1, rect.y0);
    let y_scale = y_proto.scale;
    // Column and stock plots need half a spacing next to the outermost bars.
    let barlike = |k: PlotKind| k == PlotKind::Column || k.is_stock();
    let half_bar = {
        let mut xs: Vec<f64> = data
            .iter()
            .filter(|d| barlike(d.plot.kind))
            .flat_map(|d| d.x[..d.len].iter().copied())
            .filter(|v| v.is_finite())
            .collect();
        xs.sort_by(f64::total_cmp);
        let dx = xs
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| *d > 0.0)
            .fold(f64::INFINITY, f64::min);
        if dx.is_finite() && !x_scale.is_log() {
            dx / 2.0
        } else {
            0.0
        }
    };
    // Statistical plots: the points their geometry must show; heatmaps and contours: the
    // corners of their grid.
    let stat_pts: Vec<(f64, f64)> = data
        .iter()
        .filter_map(|d| d.stat.as_ref())
        .flat_map(|s| s.extent_points())
        .chain(data.iter().flat_map(|d| {
            d.field
                .as_ref()
                .map(|f| f.extent_points(d.plot.kind))
                .unwrap_or_default()
        }))
        .chain(data.iter().flat_map(|d| {
            d.bins
                .as_ref()
                .map(|s| s.extent_points())
                .unwrap_or_default()
        }))
        .chain(data.iter().flat_map(|d| {
            d.chart
                .as_ref()
                .map(|c| c.extent_points())
                .unwrap_or_default()
        }))
        .collect();
    // Values are visited in the same order as one chained iterator over all plots would, so
    // the result is bit-identical; plain loops instead of nested iterators keep it fast.
    let plain_data = || {
        data.iter().filter(|d| {
            d.stat.is_none()
                && d.field.is_none()
                && d.bins.is_none()
                && d.chart.is_none()
                && !d.plot.kind.is_chart()
        })
    };
    // Only drawn points count: a row with a value on one axis only is skipped on both.
    let drawn: Vec<Option<Vec<bool>>> = plain_data()
        .map(|d| paired_rows(d, &x_proto, &y_proto))
        .collect();
    let pick = |v: &[f64], keep: &[bool]| -> Vec<f64> {
        v.iter()
            .zip(keep)
            .filter(|(_, k)| **k)
            .map(|(v, _)| *v)
            .collect()
    };
    let mut x_ext = Extent::new(&x_proto, |v| x_proto.is_valid(v));
    for (d, keep) in plain_data().zip(&drawn) {
        let column = barlike(d.plot.kind);
        if d.ex.is_none() && !column {
            // As below with e = 0: x, x - 0 (the same bits as x) and x + 0.
            match keep {
                None => x_ext.add_all(&d.x[..d.len], true),
                Some(k) => x_ext.add_all(&pick(&d.x[..d.len], k), true),
            }
            continue;
        }
        for i in 0..d.len {
            if keep.as_ref().is_some_and(|k| !k[i]) {
                continue;
            }
            let x = d.x[i];
            let mut e =
                d.ex.as_ref()
                    .and_then(|e| e.get(i).copied())
                    .unwrap_or(0.0)
                    .abs();
            if column {
                e = e.max(half_bar);
            }
            x_ext.add(x);
            x_ext.add(x - e);
            x_ext.add(x + e);
        }
    }
    stat_pts.iter().for_each(|p| x_ext.add(p.0));
    let x_ext = x_ext.range;
    let mut y_ext = Extent::new(&y_proto, |v| y_proto.is_valid(v));
    for (d, keep) in plain_data().zip(&drawn) {
        if let Some(s) = &d.stock {
            for v in [&s.open, &s.high, &s.low] {
                y_ext.add_all(&v[..v.len().min(d.len)], false);
            }
        }
        if d.ey.is_none() && d.bar.base.is_none() {
            // As below: top = lo = hi = y (adding a value again changes nothing).
            match keep {
                None => y_ext.add_all(&d.y[..d.len], false),
                Some(k) => y_ext.add_all(&pick(&d.y[..d.len], k), false),
            }
            continue;
        }
        for i in 0..d.len {
            if keep.as_ref().is_some_and(|k| !k[i]) {
                continue;
            }
            let top = d.top(i);
            let (lo, hi) = match &d.ey {
                Some((p, m)) => (
                    top - m.get(i).copied().unwrap_or(0.0),
                    top + p.get(i).copied().unwrap_or(0.0),
                ),
                None => (top, top),
            };
            y_ext.add(top);
            y_ext.add(lo);
            y_ext.add(hi);
        }
    }
    stat_pts.iter().for_each(|p| y_ext.add(p.1));
    let mut y_ext = y_ext.range;
    let from_zero = |d: &PlotData| {
        d.plot.kind == PlotKind::Column
            || d.stat.as_ref().is_some_and(|s| s.starts_at_zero())
            || d.chart.as_ref().is_some_and(|c| c.starts_at_zero())
    };
    if data.iter().any(from_zero) && y_proto.is_valid(0.0) {
        y_ext = y_ext.map(|(a, b)| (a.min(0.0), b.max(0.0)));
    }
    // Lollipop stems start at their baseline.
    for d in data.iter().filter(|d| d.plot.kind == PlotKind::Lollipop) {
        let base = d.plot.stem.baseline;
        if base.is_finite() && y_proto.is_valid(base) {
            y_ext = y_ext.map(|(a, b)| (a.min(base), b.max(base)));
        }
    }
    // Room for data labels above or below the outermost points.
    if !y_scale.is_log() {
        use crate::graph::LabelPosition;
        let labelled = |pos: LabelPosition| {
            data.iter()
                .any(|d| d.plot.labels.visible && d.plot.labels.position == pos)
        };
        let (up, down) = (
            labelled(LabelPosition::Above),
            labelled(LabelPosition::Below),
        );
        y_ext = y_ext.map(|(a, b)| {
            let pad = (b - a) * 0.1;
            (if down { a - pad } else { a }, if up { b + pad } else { b })
        });
    }
    let (mut xl, mut xh, x_flip) = match &categories {
        Some(names) => category_range(&axes.bottom, names.len()),
        None => axis_range(&axes.bottom, &x_proto, x_ext),
    };
    let (mut yl, mut yh, y_flip) = axis_range(y_axis, &y_proto, y_ext);
    // Isometric: widen the automatic range of the axis with more points per unit.
    let plain = |m: &AxisMap, axis: &Axis| {
        m.scale == Scale::Linear && m.custom.is_none() && axis.breaks.iter().all(|b| !b.visible)
    };
    if layer.isometric
        && categories.is_none()
        && plain(&x_proto, &axes.bottom)
        && plain(&y_proto, y_axis)
    {
        let auto =
            |a: &Axis, link: i64| a.min.is_none() && a.max.is_none() && linked(link).is_none();
        let (sx, sy) = (rect.width() / (xh - xl), rect.height() / (yh - yl));
        let widen = |lo: &mut f64, hi: &mut f64, span: f64| {
            let c = (*lo + *hi) / 2.0;
            (*lo, *hi) = (c - span / 2.0, c + span / 2.0);
        };
        if sx > sy && auto(&axes.bottom, layer.link_x) {
            widen(&mut xl, &mut xh, rect.width() / sy);
        } else if sy > sx && auto(y_axis, layer.link_y) {
            widen(&mut yl, &mut yh, rect.height() / sx);
        }
    }
    let mut x = AxisMap {
        lo: xl,
        hi: xh,
        reverse: x_proto.reverse != x_flip,
        ..x_proto
    }
    .with_breaks(&axes.bottom.breaks);
    let mut y = AxisMap {
        lo: yl,
        hi: yh,
        reverse: y_proto.reverse != y_flip,
        ..y_proto
    }
    .with_breaks(&y_axis.breaks);
    // Linked ranges come from the earlier layer, mapped onto this layer's area.
    let mut x_owner = (li, AxisSide::Bottom);
    let mut y_owner = (li, layer.y_side.side());
    if let Some(g) = linked(layer.link_x) {
        x = AxisMap {
            a: rect.x0,
            b: rect.x1,
            ..g.x.clone()
        };
        x_owner = g.x_axis;
    }
    if let Some(g) = linked(layer.link_y) {
        y = AxisMap {
            a: rect.y1,
            b: rect.y0,
            ..g.y.clone()
        };
        y_owner = g.y_axis;
    }
    let factor = |axis: &Axis| {
        display_scale(axis, &auto_axis_title(b.data, layer, axis.side).1).map_or(1.0, |s| s.0)
    };
    let (fx, fy) = (factor(&axes.bottom), factor(y_axis));
    let xt = ticks_for(
        &axes.bottom,
        &x,
        rect.width(),
        true,
        categories.as_deref(),
        fx,
    );
    let yt = ticks_for(
        y_axis,
        &y,
        rect.height(),
        false,
        y_categories.as_deref(),
        fy,
    );

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, rect.to_path(0.1), layer.background.color, id);
    }

    // Secondary axes follow the primary ticks until they have their own spacing or positions.
    let secondary = |axis: &Axis, map: &AxisMap, len, cats, factor| {
        (axis.tick_anchor.is_some() && matches!(map.scale, Scale::Linear | Scale::Sqrt)
            || !axis.tick_values.trim().is_empty()
            || axis.own_tick_spacing)
            .then(|| ticks_for(axis, map, len, axis.side.is_horizontal(), cats, factor))
    };
    let top = secondary(
        &axes.top,
        &x,
        rect.width(),
        categories.as_deref(),
        factor(&axes.top),
    );
    let other_y = if y_axis.side == AxisSide::Left {
        &axes.right
    } else {
        &axes.left
    };
    let opposite = secondary(
        other_y,
        &y,
        rect.height(),
        y_categories.as_deref(),
        factor(other_y),
    );
    let side_ticks = |side: AxisSide| match side {
        AxisSide::Bottom => &xt,
        AxisSide::Top => top.as_ref().unwrap_or(&xt),
        side if side == other_y.side => opposite.as_ref().unwrap_or(&yt),
        _ => &yt,
    };
    for axis in axes.all() {
        let ticks = side_ticks(axis.side);
        let map = if axis.side.is_horizontal() { &x } else { &y };
        let gp = lp
            .child("axes")
            .child(Axes::segment(axis.side))
            .child("grid");
        for (style, vals, seg) in [
            (&axis.grid.minor, &ticks.minor, "minor"),
            (&axis.grid.major, &ticks.major, "major"),
        ] {
            if !style.visible {
                continue;
            }
            let mut path = BezPath::new();
            for &v in vals.iter().filter(|v| map.shows(**v)) {
                let p = map.to_pt(v);
                if axis.side.is_horizontal() {
                    line_across_gaps(&mut path, (rect.y0, rect.y1), &y.gaps(), |q| (p, q));
                } else {
                    line_across_gaps(&mut path, (rect.x0, rect.x1), &x.gaps(), |q| (q, p));
                }
            }
            let id = b.id(&gp.child(seg));
            push_line(out, path, style, Cap::Butt, id);
        }
    }

    draw_references(b, out, layer, rect, (&x, &y), &lp);

    let geometry = LayerGeometry {
        rect,
        x: x.clone(),
        y: y.clone(),
        x_axis: x_owner,
        y_axis: y_owner,
        x_step: xt.step,
        y_step: yt.step,
        polar: None,
        ternary: None,
        three_d: None,
    };
    // Annotations of this layer below the data.
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // Data, clipped to the plot area.
    let mut data_items = Vec::new();
    // The clip below.
    let view = layer.clip.then(|| rect.inflate(0.5, 0.5));
    let shared: Vec<usize> = (0..data.len())
        .filter(|&i| {
            let d = &data[i];
            d.plot.kind == PlotKind::Column && (d.bar.n > 1 || d.bar.base.is_some())
        })
        .collect();
    if !shared.is_empty() {
        let spacing = super::plots::point_spacing(shared.iter().map(|&i| &data[i]), &x);
        for i in shared {
            data[i].bar.spacing = Some(spacing);
        }
    }
    // In a waterfall with the first plot in front, the plots are drawn last to first.
    let mut order: Vec<usize> = (0..data.len()).collect();
    if waterfall.is_some() && wf.first_in_front {
        order.reverse();
    }
    for &j in &order {
        let d = &data[j];
        let pp = lp.child(format!("plot:{}", d.index));
        if let Some(geom) = &d.chart {
            super::stat_charts::draw(b, &mut data_items, d, geom, (&x, &y), &pp);
            continue;
        }
        if d.plot.kind.is_chart() {
            // Without data (no geometry) a chart draws nothing.
            continue;
        }
        if let Some(bases) = &waterfall {
            let id = b.id(&pp);
            super::waterfall::draw_fill(&mut data_items, layer, d, bases[j], (&x, &y), id);
        }
        let ids = super::plots::PlotIds {
            plot: b.id(&pp),
            errors: b.id(&pp.child("errors")),
            drop_lines: b.id(&pp.child("drop_lines")),
            labels: b.id(&pp.child("labels")),
            contour_labels: if d.field.is_some() {
                b.id(&pp.child("contour").child("label_font"))
            } else {
                ObjectId(0)
            },
        };
        if let Some((rows, front)) = b.front_rows(li, d.index, &pp) {
            let front_ids = super::plots::PlotIds {
                plot: front,
                errors: front,
                drop_lines: front,
                labels: front,
                contour_labels: front,
            };
            for (ids, selected) in [(&ids, false), (&front_ids, true)] {
                super::plots::draw_plot(
                    &mut data_items,
                    d,
                    (&x, &y),
                    ids,
                    view,
                    b.opts,
                    (b.opts.pick_plot == Some((li, d.index))).then_some(&mut b.pick_points),
                    Some((rows, selected)),
                );
            }
        } else {
            let picks = (b.opts.pick_plot == Some((li, d.index))).then_some(&mut b.pick_points);
            super::plots::draw_plot(
                &mut data_items,
                d,
                (&x, &y),
                &ids,
                view,
                b.opts,
                picks,
                None,
            );
        }
    }
    // Plots whose data cannot be drawn say why, in the middle of the plot area.
    let mut warnings = Vec::new();
    for d in &data {
        let kind = d.plot.kind;
        let warning = d
            .field
            .as_ref()
            .and_then(|f| f.warning(kind))
            .or_else(|| d.vector.as_ref().and_then(|v| v.warning(kind)))
            .or_else(|| {
                (kind == PlotKind::PolarMap)
                    .then(|| "Polar map: needs a polar layer (layer coordinates: polar)".into())
            });
        if let Some(text) = warning {
            let pp = lp.child(format!("plot:{}", d.index));
            warnings.push((b.id(&pp), text.clone()));
            b.warnings.push((pp, text));
        }
    }
    let warn_font = crate::style::Font {
        color: novaplot_core::Color::rgb(0xb0, 0x20, 0x20),
        ..crate::style::Font::sized(9.0)
    };
    for (k, (id, text)) in warnings.iter().enumerate() {
        let pos = rect.center() + (0.0, k as f64 * warn_font.size * 1.5);
        draw_text(out, pos, Anchor::Center, text, &warn_font, 0.0, *id);
    }
    if !data_items.is_empty() {
        let gaps = !x.breaks.is_empty() || !y.breaks.is_empty();
        if layer.clip || gaps {
            // Without clipping, only the gaps of breaks are cut out (of a generous area).
            let area = if layer.clip {
                rect.inflate(0.5, 0.5)
            } else {
                page.inflate(page.width() * 10.0, page.height() * 10.0)
            };
            let mut g = Group::new().with_clip(clip_without_gaps(area, &x.gaps(), &y.gaps()));
            g.children = data_items;
            out.push(g.into());
        } else {
            out.append(&mut data_items);
        }
    }

    // A Pareto chart's percent scale replaces the ticks and labels of an unused right axis.
    let percent_right =
        super::stat_charts::owns_right_scale(&data) && layer.y_side.side() != AxisSide::Right;
    for axis in axes.all() {
        if axis.visible {
            let horizontal = axis.side.is_horizontal();
            let bare;
            let axis = if percent_right && axis.side == AxisSide::Right {
                let mut a = axis.clone();
                a.major_ticks.visible = false;
                a.minor_ticks.visible = false;
                a.labels.visible = false;
                bare = a;
                &bare
            } else {
                axis
            };
            let ticks = side_ticks(axis.side);
            let (map, cats) = if horizontal {
                (&x, categories.as_deref())
            } else {
                (&y, y_categories.as_deref())
            };
            let table = table_texts(b, &data, axis, ticks, horizontal);
            // The data uses the bottom axis and the Y axis of `y_side`.
            let used = horizontal || axis.side == layer.y_side.side();
            let colored = match data.first() {
                Some(d) if axis.color_from_plot && used => {
                    Some(with_color(axis, d.plot.main_color()))
                }
                _ => None,
            };
            let axis = colored.as_ref().unwrap_or(axis);
            draw_axis(b, out, axis, (map, ticks, cats, &table), rect, &lp, layer);
        }
    }

    super::colorbar::draw(b, out, &bars, rect, &lp);
    super::stat_charts::draw_outside(b, out, &data, rect, (&x, &y), &lp);

    if layer.legend.visible {
        // A legend outside on the right goes beyond the colour bars there.
        let mut legend_rect = rect;
        if layer.legend.position == crate::graph::LegendPosition::OutsideRight {
            legend_rect.x1 = super::colorbar::right_extent(&bars, rect);
        }
        super::legend::draw_legend(b, out, graph, li, legend_rect, &lp);
    }
    geometry
}

/// `axis` with line, ticks, tick labels and title in colour `c`.
fn with_color(axis: &Axis, c: novaplot_core::Color) -> Axis {
    let mut a = axis.clone();
    a.line.color = c;
    a.major_ticks.color = c;
    a.minor_ticks.color = c;
    a.labels.font.color = c;
    a.title.font.color = c;
    a
}

/// Break marks on an axis line:`along(p)` is the point of the line at axis coordinate `p`.
fn break_marks(
    gaps: &[(f64, f64, MapBreak)],
    horizontal: bool,
    along: impl Fn(f64) -> Point,
) -> BezPath {
    // Unit vector along the axis (rightwards / upwards) and across it.
    let (t, n) = if horizontal {
        (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0))
    } else {
        (Vec2::new(0.0, -1.0), Vec2::new(1.0, 0.0))
    };
    let mut path = BezPath::new();
    for &(g0, g1, b) in gaps {
        let h = b.mark_size.max(0.0);
        match b.marks {
            BreakMarks::Slashes => {
                for c in [along(g0), along(g1)] {
                    path.move_to(c - t * (0.25 * h) + n * (0.5 * h));
                    path.line_to(c + t * (0.25 * h) - n * (0.5 * h));
                }
            }
            BreakMarks::Zigzag => {
                let d = g1 - g0;
                path.move_to(along(g0));
                path.line_to(along(g0 + d / 4.0) + n * (0.5 * h));
                path.line_to(along(g0 + d * 0.75) - n * (0.5 * h));
                path.line_to(along(g1));
            }
            BreakMarks::None => {}
        }
    }
    path
}

/// Adds a straight line from page coordinate `lo` to `hi` (`lo` < `hi`) along one direction
/// to `path`, interrupted at `gaps` (sorted, as from [`AxisMap::gaps`]); `at(q)` is the point
/// at coordinate `q` of the line.
fn line_across_gaps(
    path: &mut BezPath,
    (lo, hi): (f64, f64),
    gaps: &[(f64, f64)],
    at: impl Fn(f64) -> (f64, f64),
) {
    let mut start = lo;
    for &(g0, g1) in gaps.iter().chain(std::iter::once(&(hi, hi))) {
        let end = g0.min(hi);
        if end > start {
            path.move_to(at(start));
            path.line_to(at(end));
        }
        start = start.max(g1);
    }
}

/// `area` without the vertical bands `x_gaps` and the horizontal bands `y_gaps` (page
/// coordinates), as a path of rectangles.
fn clip_without_gaps(area: Rect, x_gaps: &[(f64, f64)], y_gaps: &[(f64, f64)]) -> BezPath {
    let pieces = |lo: f64, hi: f64, gaps: &[(f64, f64)]| {
        let mut out = Vec::with_capacity(gaps.len() + 1);
        let mut start = lo;
        for &(g0, g1) in gaps {
            out.push((start, g0));
            start = g1;
        }
        out.push((start, hi));
        out
    };
    let mut path = BezPath::new();
    for (x0, x1) in pieces(area.x0, area.x1, x_gaps) {
        for (y0, y1) in pieces(area.y0, area.y1, y_gaps) {
            if x1 > x0 && y1 > y0 {
                path.extend(Rect::new(x0, y0, x1, y1).path_elements(0.1));
            }
        }
    }
    path
}

/// Texts of the tick-label table rows of `axis` at its major ticks (one list per row of
/// [`crate::TickLabels::table`], empty for hidden rows). The row shown at a tick is the row of
/// the nearest point of the first plot reading the row's workbook (else the first plot).
fn table_texts(
    b: &Builder,
    data: &[PlotData],
    axis: &Axis,
    ticks: &TickSet,
    horizontal: bool,
) -> Vec<Vec<String>> {
    axis.labels
        .table
        .iter()
        .map(|row| {
            let Some(d) = (row.visible)
                .then(|| {
                    data.iter()
                        .find(|d| d.plot.uses_sheet(&row.book))
                        .or(data.first())
                })
                .flatten()
            else {
                return Vec::new();
            };
            let cells: Vec<String> = match b.data.texts(&row.book, &row.column) {
                Some(t) => t.to_vec(),
                None => b
                    .data
                    .values(&row.book, &row.column)
                    .map(|v| v.iter().map(|x| format_sig(*x, row.digits)).collect())
                    .unwrap_or_default(),
            };
            let pos = if horizontal { &d.x } else { &d.y };
            ticks
                .major
                .iter()
                .map(|&v| {
                    (0..d.len.min(pos.len()))
                        .filter(|&i| pos[i].is_finite())
                        .min_by(|&i, &j| (pos[i] - v).abs().total_cmp(&(pos[j] - v).abs()))
                        .and_then(|i| cells.get(i).cloned())
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// The axis title generated from the long name and unit of the plotted columns, e.g.
/// `Time (s)` (empty when there is none).
/// It names the column of the first plot, also when several plots share the axis.
pub fn generated_axis_title(data: &dyn super::DataSource, layer: &Layer, side: AxisSide) -> String {
    let (name, unit) = axis_title_parts(data, layer, side, false);
    join_title(name, &unit)
}

/// Default axis title from the plotted columns: (name, unit).
pub(super) fn auto_axis_title(
    data: &dyn super::DataSource,
    layer: &Layer,
    side: AxisSide,
) -> (String, String) {
    axis_title_parts(data, layer, side, true)
}

/// `name (unit)`, or just the name without a unit.
fn join_title(name: String, unit: &str) -> String {
    if unit.is_empty() {
        name
    } else {
        format!("{name} ({unit})")
    }
}

/// The factor from the unit `unit` of the column on `axis` to its display unit, with that
/// unit; `None` without a display unit or when it does not fit the column's unit.
fn display_scale(axis: &Axis, unit: &str) -> Option<(f64, String)> {
    let to = axis.display_unit.trim();
    if to.is_empty() {
        return None;
    }
    crate::units::unit_factor(unit, to).map(|f| (f, to.to_owned()))
}

/// Axis title from the plotted columns: (name, unit). With `combine`, Y columns of several
/// plots with different long names and one unit give "Value (unit)".
fn axis_title_parts(
    data: &dyn super::DataSource,
    layer: &Layer,
    side: AxisSide,
    combine: bool,
) -> (String, String) {
    let Some(p) = layer.plots.first() else {
        return (String::new(), String::new());
    };
    let horizontal = side.is_horizontal();
    let fixed = |s: &str| (s.to_owned(), String::new());
    match (p.kind, horizontal) {
        (PlotKind::Histogram, false) => return fixed(p.stat.normalize.axis_title()),
        (PlotKind::Ecdf, false) => return fixed("Cumulative probability"),
        // The categories name the ridges.
        (PlotKind::Ridgeline, false) => return fixed(""),
        (PlotKind::Qq, true) => return fixed("Theoretical quantiles"),
        (PlotKind::BlandAltman, true) => {
            return fixed(&format!("Mean of {} and {}", p.x_column, p.y_column));
        }
        (PlotKind::BlandAltman, false) => {
            let unit = if p.chart.percent_difference {
                " (%)"
            } else {
                ""
            };
            return fixed(&format!("{} − {}{unit}", p.x_column, p.y_column));
        }
        // The study names and lying raincloud groups name themselves.
        (PlotKind::Forest, false) => return fixed(""),
        (PlotKind::Raincloud, false) if p.chart.horizontal => return fixed(""),
        // The categories name the groups; only a text X column has a title of its own.
        (k, true)
            if k.is_grouped()
                && !(k == PlotKind::Raincloud && p.chart.horizontal)
                && data.texts(p.x_sheet(), &p.x_column).is_none() =>
        {
            return fixed("");
        }
        _ => {}
    }
    let Some((sheet, col)) = axis_column(p, horizontal) else {
        return fixed("");
    };
    let col = &col.to_owned();
    let display_in = |sheet: &str, col: &str| -> Option<(String, String)> {
        let (name, unit) = data.label(sheet, col)?;
        Some((
            if name.is_empty() {
                col.to_owned()
            } else {
                name
            },
            unit,
        ))
    };
    let Some((name, unit)) = display_in(sheet, col) else {
        return (col.clone(), String::new());
    };
    if combine && !horizontal && layer.plots.len() > 1 {
        let labels: Vec<(String, String)> = layer
            .plots
            .iter()
            .filter_map(|p| display_in(&p.source, &p.y_column))
            .collect();
        let names: BTreeSet<&str> = labels.iter().map(|(n, _)| n.as_str()).collect();
        let units: BTreeSet<&str> = labels.iter().map(|(_, u)| u.as_str()).collect();
        if names.len() > 1 && units.len() > 1 {
            // Several quantities in different units: name them all rather than claim the
            // first plot's unit for the axis ("Temperature, Pressure", not "Value (°C)").
            let mut seen = BTreeSet::new();
            let list: Vec<&str> = labels
                .iter()
                .map(|(n, _)| n.as_str())
                .filter(|n| seen.insert(*n))
                .collect();
            return (list.join(", "), String::new());
        }
        if names.len() > 1 && !unit.is_empty() {
            return ("Value".into(), unit);
        }
    }
    (name, unit)
}

/// Outward and inward extent of tick marks in points.
fn tick_extent(t: &Ticks) -> (f64, f64) {
    if !t.visible {
        return (0.0, 0.0);
    }
    let l = t.length;
    match t.direction {
        TickDirection::Out => (l, 0.0),
        TickDirection::In => (0.0, l),
        TickDirection::Both => (l, l),
    }
}

/// Writes the tick labels of one axis.
enum Labeler<'a> {
    Numbers(TickFormatter),
    Dates(DateFormatter),
    Categories(&'a [String]),
    /// d or q of a 2θ axis value, with the wavelength (see [`crate::axis::ShowAs`]).
    Derived(TickFormatter, crate::axis::ShowAs, f64),
}

impl Labeler<'_> {
    fn format(&self, v: f64) -> String {
        match self {
            Labeler::Numbers(f) => f.format(v),
            Labeler::Derived(f, show, lambda) => f.format(show.value_at(v, *lambda)),
            Labeler::Dates(f) => f.format(v),
            Labeler::Categories(names) => {
                let i = v.round();
                if i >= 1.0 && (v - i).abs() < 1e-9 {
                    names.get(i as usize - 1).cloned().unwrap_or_default()
                } else {
                    String::new()
                }
            }
        }
    }
}

fn draw_axis(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    axis: &Axis,
    (map, ticks, categories, table): (&AxisMap, &TickSet, Option<&[String]>, &[Vec<String>]),
    rect: Rect,
    lp: &ObjectPath,
    layer: &Layer,
) {
    let ap = lp.child("axes").child(Axes::segment(axis.side));
    let (start, end, normal) = match axis.side {
        AxisSide::Bottom => (
            Point::new(rect.x0, rect.y1),
            Point::new(rect.x1, rect.y1),
            Vec2::new(0.0, 1.0),
        ),
        AxisSide::Top => (
            Point::new(rect.x0, rect.y0),
            Point::new(rect.x1, rect.y0),
            Vec2::new(0.0, -1.0),
        ),
        AxisSide::Left => (
            Point::new(rect.x0, rect.y1),
            Point::new(rect.x0, rect.y0),
            Vec2::new(-1.0, 0.0),
        ),
        AxisSide::Right => (
            Point::new(rect.x1, rect.y1),
            Point::new(rect.x1, rect.y0),
            Vec2::new(1.0, 0.0),
        ),
    };
    let shift = normal * axis.offset.max(0.0);
    let (start, end) = (start + shift, end + shift);
    let horizontal = axis.side.is_horizontal();
    // Labels showing d or q of a 2θ axis: ticks on round values of that quantity, computed
    // from the current range (so they follow zoom and pan).
    let derived = (horizontal
        && categories.is_none()
        && map.scale == Scale::Linear
        && map.custom.is_none()
        && map.breaks.is_empty())
    .then(|| {
        let target = (rect.width() / 55.0).round().clamp(2.0, 10.0) as usize;
        crate::axis::derived_ticks(
            axis,
            map.lo,
            map.hi,
            target,
            axis.minor_count.max(0) as usize,
        )
    })
    .flatten();
    let ticks = derived.as_ref().map_or(ticks, |d| &d.0);
    let at = |v: f64| -> Point {
        let p = map.to_pt(v);
        if horizontal {
            Point::new(p, start.y)
        } else {
            Point::new(start.x, p)
        }
    };

    let line_id = b.id(&ap);
    let along = |p: f64| -> Point {
        if horizontal {
            Point::new(p, start.y)
        } else {
            Point::new(start.x, p)
        }
    };
    let gaps = map.gap_marks();
    let mut line = BezPath::new();
    let (s, e) = if horizontal {
        (start.x, end.x)
    } else {
        (start.y, end.y)
    };
    let mut from = s.min(e);
    for (g0, g1, _) in &gaps {
        line.move_to(along(from));
        line.line_to(along(*g0));
        from = *g1;
    }
    line.move_to(along(from));
    line.line_to(along(s.max(e)));
    let cap = if gaps.is_empty() {
        Cap::Square
    } else {
        Cap::Butt
    };
    push_line(out, line, &axis.line, cap, line_id);
    let marks = break_marks(&gaps, horizontal, along);
    push_line(out, marks, &axis.line, Cap::Butt, line_id);

    let mut out_extent: f64 = 0.0;
    for (t, vals, seg) in [
        (&axis.minor_ticks, &ticks.minor, "minor_ticks"),
        (&axis.major_ticks, &ticks.major, "major_ticks"),
    ] {
        let (o, i) = tick_extent(t);
        out_extent = out_extent.max(o);
        if !t.visible || t.width <= 0.0 || t.length <= 0.0 || t.color.a == 0 {
            continue;
        }
        let mut path = BezPath::new();
        for &v in vals.iter().filter(|v| map.shows(**v)) {
            let p = at(v);
            path.move_to(p + normal * o);
            path.line_to(p - normal * i);
        }
        if path.elements().is_empty() {
            continue;
        }
        let id = b.id(&ap.child(seg));
        out.push(
            StrokePath::new(path, Stroke::new(t.width), color(t.color))
                .with_id(id)
                .into(),
        );
    }

    // With automatic title and number format, very small or large values get a metric
    // prefix on the unit instead of long numbers (0.008 V → 8 mV).
    // A display unit chosen by the user scales the labels the same way (QOL-25).
    // An empty title is generated in full; a written one that follows the columns names the
    // column of the first plot (as `generated_axis_title`).
    let combine = axis.title.text.is_empty();
    let (gen_name, gen_unit) = axis_title_parts(b.data, layer, axis.side, combine);
    let auto_title = axis
        .title
        .follows_columns(&join_title(gen_name.clone(), &gen_unit));
    let (gen_name, gen_unit) = match axis.show_as.title().filter(|_| derived.is_some()) {
        Some((name, unit)) => (name.to_owned(), unit.to_owned()),
        None => (gen_name, gen_unit),
    };
    let linear = map.scale == Scale::Linear && categories.is_none() && derived.is_none();
    let shown = display_scale(axis, &gen_unit).filter(|_| linear);
    let si = match shown {
        Some(s) => Some(s),
        // Only for an empty title, so a written-out "Time (s)" keeps its unit.
        None => (auto_title && combine && axis.labels.format == NumberFormat::Auto && linear)
            .then(|| si_unit_scale(ticks, &gen_unit))
            .flatten(),
    };
    let (title_name, title_unit) = match (auto_title, &si) {
        (true, Some((_, unit))) => (gen_name, unit.clone()),
        (true, None) => (gen_name, gen_unit),
        (false, _) => (axis.title.text.clone(), String::new()),
    };

    let decimals = axis.labels.decimals.map(|d| d.round().max(0.0) as usize);
    let (pre, suf) = (&axis.labels.prefix, &axis.labels.suffix);
    let mut f = match (categories, si) {
        _ if derived.is_some() => Labeler::Derived(
            TickFormatter::new(
                derived.as_ref().map_or(ticks, |d| &d.1),
                axis.labels.format,
                decimals,
                Scale::Linear,
                pre,
                suf,
            ),
            axis.show_as,
            axis.wavelength,
        ),
        (Some(names), _) => Labeler::Categories(names),
        _ if map.scale == Scale::DateTime => Labeler::Dates(DateFormatter::new(ticks, pre, suf)),
        (None, Some((factor, _))) => Labeler::Numbers(TickFormatter::scaled(
            ticks,
            factor,
            axis.labels.format,
            decimals,
            pre,
            suf,
        )),
        (None, None) => Labeler::Numbers(TickFormatter::new(
            ticks,
            axis.labels.format,
            decimals,
            map.scale,
            pre,
            suf,
        )),
    };
    if decimals.is_none()
        && axis.labels.format == NumberFormat::Auto
        && (!axis.tick_values.trim().is_empty()
            || axis.tick_anchor.is_some() && matches!(map.scale, Scale::Linear | Scale::Sqrt))
        && let Labeler::Numbers(format) | Labeler::Derived(format, ..) = &mut f
    {
        format.use_position_precision();
    }
    // Time-only labels: the common date is written once, after the title.
    let date_context = match &f {
        Labeler::Dates(d) => d.context().map(str::to_owned),
        _ => None,
    };

    // Tick labels.
    let mut label_depth: f64 = 0.0;
    let gap = out_extent + axis.labels.offset;
    if axis.labels.visible {
        let rot = axis.labels.rotation;
        let anchor = match axis.side {
            AxisSide::Bottom if rot > 0.0 => Anchor::TopRight,
            AxisSide::Bottom if rot < 0.0 => Anchor::TopLeft,
            AxisSide::Bottom => Anchor::Top,
            AxisSide::Top => Anchor::Bottom,
            AxisSide::Left => Anchor::Right,
            AxisSide::Right => Anchor::Left,
        };
        let id = b.id(&ap.child("labels"));
        let mut bounds: Option<Rect> = None;
        // Formatted numbers use markup (`×10^{n}` exponents), whatever the user's flag says.
        let font = crate::style::Font {
            markup: true,
            ..axis.labels.font.clone()
        };
        for &v in ticks.major.iter().filter(|v| map.shows(**v)) {
            let r = draw_text(
                out,
                at(v) + normal * gap,
                anchor,
                &f.format(v),
                &font,
                rot,
                id,
            );
            bounds = Some(bounds.map_or(r, |b| b.union(r)));
        }
        if let Some(bounds) = bounds {
            label_depth = if horizontal {
                bounds.height()
            } else {
                bounds.width()
            };
        }
    }

    // Tick-label table: one line of texts per row, further out than the labels.
    let mut depth = gap + label_depth;
    for (ri, (row, texts)) in axis.labels.table.iter().zip(table).enumerate() {
        if !row.visible {
            continue;
        }
        depth += 2.0;
        let id = b.id(&ap.child("labels").child(format!("row:{ri}")));
        let anchor = match axis.side {
            AxisSide::Bottom => Anchor::Top,
            AxisSide::Top => Anchor::Bottom,
            AxisSide::Left => Anchor::Right,
            AxisSide::Right => Anchor::Left,
        };
        let size = |r: Rect| if horizontal { r.height() } else { r.width() };
        let mut row_depth: f64 = 0.0;
        for (&v, text) in ticks.major.iter().zip(texts) {
            if map.shows(v) && !text.is_empty() {
                let r = draw_text(
                    out,
                    at(v) + normal * depth,
                    anchor,
                    text,
                    &row.font,
                    0.0,
                    id,
                );
                row_depth = row_depth.max(size(r));
            }
        }
        if !row.title.is_empty() {
            // Before the row (left of the axis start), or above a vertical axis.
            let (x0, y0) = (start.x.min(end.x), start.y.min(end.y));
            let (pos, anchor) = match axis.side {
                AxisSide::Bottom => (Point::new(x0 - 6.0, start.y + depth), Anchor::TopRight),
                AxisSide::Top => (Point::new(x0 - 6.0, start.y - depth), Anchor::BottomRight),
                AxisSide::Left => (Point::new(start.x - depth, y0 - 4.0), Anchor::BottomRight),
                AxisSide::Right => (Point::new(start.x + depth, y0 - 4.0), Anchor::BottomLeft),
            };
            let r = draw_text(out, pos, anchor, &row.title, &row.font, 0.0, id);
            if horizontal {
                row_depth = row_depth.max(r.height());
            }
        }
        depth += if row_depth > 0.0 {
            row_depth
        } else {
            row.font.size
        };
    }
    label_depth = depth - gap;

    // Title.
    if axis.title.visible {
        let mut text = join_title(title_name, &title_unit);
        if let Some(date) = date_context {
            text = if text.is_empty() {
                date
            } else {
                format!("{text}, {date}")
            };
        }
        if !text.is_empty() {
            let mid = start.midpoint(end);
            let pos = mid + normal * (gap + label_depth + axis.title.offset);
            let (anchor, rot) = match axis.side {
                AxisSide::Bottom => (Anchor::Top, 0.0),
                AxisSide::Top => (Anchor::Bottom, 0.0),
                AxisSide::Left => (Anchor::Bottom, 90.0),
                AxisSide::Right => (Anchor::Bottom, -90.0),
            };
            let id = b.id(&ap.child("title"));
            draw_text(out, pos, anchor, &text, &axis.title.font, rot, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference for [`Extent`]: one ordered fold.
    fn extent_by(
        values: impl IntoIterator<Item = f64>,
        valid: impl Fn(f64) -> bool,
    ) -> Option<(f64, f64)> {
        values
            .into_iter()
            .filter(|v| v.is_finite() && valid(*v))
            .fold(None, |acc, v| match acc {
                None => Some((v, v)),
                Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
            })
    }

    /// Columns `T` (Time, s), `C` (Temperature, °C), `P` (Pressure, kPa), `D` (Dew point, °C).
    struct Units;

    impl super::super::DataSource for Units {
        fn values(&self, _: &str, _: &str) -> Option<std::sync::Arc<[f64]>> {
            Some(vec![0.0, 1.0].into())
        }
        fn label(&self, _: &str, column: &str) -> Option<(String, String)> {
            let (n, u) = match column {
                "T" => ("Time", "s"),
                "C" => ("Temperature", "°C"),
                "P" => ("Pressure", "kPa"),
                "D" => ("Dew point", "°C"),
                _ => return None,
            };
            Some((n.into(), u.into()))
        }
    }

    /// A Y axis shared by several quantities: one unit gives "Value (unit)", different units
    /// list the quantities and claim no unit.
    #[test]
    fn shared_axis_title_respects_units() {
        let layer = |ys: &[&str]| {
            let mut l = crate::graph::Layer::default();
            for (i, y) in ys.iter().enumerate() {
                l.plots.push(crate::graph::Plot::new("B", "T", y, i));
            }
            l
        };
        let title = |ys: &[&str]| auto_axis_title(&Units, &layer(ys), AxisSide::Left);
        assert_eq!(title(&["C"]), ("Temperature".into(), "°C".into()));
        assert_eq!(title(&["C", "D"]), ("Value".into(), "°C".into()));
        assert_eq!(
            title(&["C", "P"]),
            ("Temperature, Pressure".into(), String::new())
        );
    }

    #[test]
    fn fast_extent_matches_ordered_fold_bit_for_bit() {
        let bits = |r: Option<(f64, f64)>| r.map(|(a, b)| (a.to_bits(), b.to_bits()));
        let cases: Vec<Vec<f64>> = vec![
            vec![],
            vec![f64::NAN, f64::INFINITY],
            (0..1000).map(f64::from).collect(),
            (0..1001).map(|i| f64::from(i) - 500.0).collect(),
            vec![3.0, -0.0, 5.0, 0.0, 7.0, 1.0, 2.0],
            vec![-0.0, -0.0, 0.0, -0.0, 0.0],
            vec![-4.0, -0.0, -1.0, -2.0, f64::NAN, -3.0],
            vec![0.5, -1.0, 1e300, -1e300, f64::NEG_INFINITY, 0.25],
            vec![0.0, 2.0, 3.0, 4.0, 5.0, -0.0, 7.0, 8.0, 9.0],
        ];
        for scale in [Scale::Linear, Scale::Log10, Scale::Sqrt] {
            let map = AxisMap::new(0.0, 1.0, scale, 0.0, 100.0);
            let valid = |v: f64| map.is_valid(v);
            for (prior, values) in [None, Some(-0.0), Some(0.0), Some(4.0)]
                .into_iter()
                .flat_map(|p| cases.iter().map(move |c| (p, c)))
            {
                for plus_zero in [false, true] {
                    let seq = prior.into_iter().chain(values.iter().flat_map(|&v| {
                        let extra = plus_zero.then_some(v + 0.0);
                        std::iter::once(v).chain(extra)
                    }));
                    let expected = extent_by(seq, valid);
                    let mut e = Extent::new(&map, valid);
                    if let Some(p) = prior {
                        e.add(p);
                    }
                    e.add_all(values, plus_zero);
                    assert_eq!(
                        bits(e.range),
                        bits(expected),
                        "{scale:?} {prior:?} {values:?} {plus_zero}"
                    );
                }
            }
        }
    }

    #[test]
    fn mapper_matches_to_pt() {
        let breaks = [AxisBreak {
            visible: true,
            from: 20.0,
            to: 60.0,
            ..AxisBreak::default()
        }];
        for scale in [Scale::Linear, Scale::Log10, Scale::SymLog] {
            for reverse in [false, true] {
                let m = AxisMap {
                    reverse,
                    ..AxisMap::new(1.0, 100.0, scale, 10.0, 210.0)
                }
                .with_breaks(&breaks);
                let f = m.mapper();
                for v in [-5.0, 0.0, 0.5, 1.0, 7.3, 20.0, 33.0, 60.0, 99.9, 100.0, 1e3] {
                    assert_eq!(f.to_pt(v).to_bits(), m.to_pt(v).to_bits(), "{scale:?} {v}");
                }
            }
        }
    }

    #[test]
    fn axis_map_roundtrip() {
        let m = AxisMap::new(1.0, 100.0, Scale::Log10, 0.0, 200.0);
        assert!((m.to_pt(10.0) - 100.0).abs() < 1e-9);
        assert!((m.from_pt(100.0) - 10.0).abs() < 1e-9);
        let (a, b) = m.zoomed(0.5, 100.0);
        assert!((a - 10f64.powf(0.5)).abs() < 1e-9 && (b - 10f64.powf(1.5)).abs() < 1e-9);
        let (a, b) = m.panned(100.0);
        assert!((a - 0.1).abs() < 1e-9 && (b - 10.0).abs() < 1e-9);
        let r = AxisMap {
            reverse: true,
            scale: Scale::Linear,
            lo: 0.0,
            hi: 10.0,
            ..m
        };
        assert_eq!(r.to_pt(0.0), 200.0);
        assert_eq!(r.from_pt(200.0), 0.0);
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn breaks_map_piecewise_and_invertibly() {
        // 0…100 with 10…90 left out: 0…10 fills the first half, 90…100 the second.
        let m = AxisMap::new(0.0, 100.0, Scale::Linear, 0.0, 200.0)
            .with_breaks(&[AxisBreak::new(10.0, 90.0, 50.0)]);
        assert_eq!(m.breaks.len(), 1);
        assert_eq!(m.gaps(), vec![(97.0, 103.0)]);
        assert!(close(m.to_pt(5.0), 48.5) && close(m.to_pt(10.0), 97.0));
        assert!(close(m.to_pt(90.0), 103.0) && close(m.to_pt(95.0), 151.5));
        // Values inside the break fall into the gap, so the mapping stays invertible.
        assert!(close(m.to_pt(50.0), 100.0));
        for v in [-20.0, 0.0, 3.0, 10.0, 42.0, 90.0, 99.0, 130.0] {
            assert!(close(m.from_pt(m.to_pt(v)), v), "{v}");
        }
        assert!(m.in_break(50.0) && !m.in_break(10.0) && m.shows(90.0) && !m.shows(120.0));
        assert_eq!(m.segments(), vec![(0.0, 10.0, 97.0), (90.0, 100.0, 97.0)]);
        // Panning by a few points moves both ends by the scale of their part.
        let (a, b) = m.panned(9.7);
        assert!(close(a, -1.0) && close(b, 99.0), "{a} {b}");
        let (a, b) = m.zoomed(1.0, 77.0);
        assert!(close(a, 0.0) && close(b, 100.0));
        // Reversed: the gap mirrors.
        let r = AxisMap {
            reverse: true,
            ..m.clone()
        };
        assert!(close(r.to_pt(5.0), 151.5));
        assert!(close(r.from_pt(151.5), 5.0));
    }

    #[test]
    fn breaks_on_log_axes_and_invalid_breaks() {
        let m = AxisMap::new(1.0, 1e6, Scale::Log10, 0.0, 100.0).with_breaks(&[
            AxisBreak::new(100.0, 1e4, 40.0),
            // Overlaps the first break: ignored.
            AxisBreak::new(5e3, 2e4, 70.0),
            // Outside the range: ignored.
            AxisBreak::new(1e7, 1e8, 90.0),
            AxisBreak {
                visible: false,
                ..AxisBreak::new(2e4, 3e4, 80.0)
            },
        ]);
        assert_eq!(m.breaks.len(), 1);
        // 1…100 (two decades) fills 0…37 pt, 10⁴…10⁶ fills 43…100 pt.
        assert!(close(m.to_pt(10.0), 18.5));
        assert!(close(m.to_pt(1e5), 71.5));
        assert!(close(m.from_pt(71.5), 1e5));
        // Gaps out of order along the axis are dropped too.
        let m = AxisMap::new(0.0, 10.0, Scale::Linear, 0.0, 100.0).with_breaks(&[
            AxisBreak::new(2.0, 3.0, 60.0),
            AxisBreak::new(5.0, 6.0, 30.0),
        ]);
        assert_eq!(m.breaks.len(), 1);
    }
}
