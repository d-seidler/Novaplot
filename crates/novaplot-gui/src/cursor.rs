//! Data reader and cursors: read exact values off a graph.
//!
//! The reader snaps to the data point nearest to the pointer (in screen distance, over the
//! visible plots of all layers drawn on the hovered plot area, so double-Y layers count) and
//! shows its values. Two cursors A and B sit on curves: they are dragged with the mouse or moved
//! point by point with the arrow keys, and a read-out shows their values, the differences and
//! statistics of the curve between them. All of this is view state: nothing is saved in the
//! project and nothing goes into the undo history.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, FontId, Id, Key, Modifiers, Pos2, Rect, Response, Shape, Stroke};
use novaplot_core::props::ObjectPath;
use novaplot_plot::scene::LayerGeometry;
use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind, DataSource, Graph, ReferenceAxis};
use novaplot_render::kurbo::Point;
use novaplot_session::{CALLOUT_OFFSET, format_number};

use crate::graph_view::ViewEvent;
use crate::theme;

/// Screen distance in points within which a press grabs a cursor marker.
const GRAB_RADIUS: f32 = 8.0;

/// Points an arrow key moves a cursor with Shift held.
const BIG_STEP: isize = 10;

/// What the pointer does on the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorMode {
    /// Normal selection and editing.
    #[default]
    Off,
    /// Hovering shows the nearest data point; a click pins a cursor.
    Reader,
    /// Cursors A and B with a read-out.
    Cursors,
    /// A box dragged around data points (or a click on one) selects their worksheet rows
    /// (`graph_view/point_select.rs`).
    Points,
}

/// A cursor on the curve of plot `plot` in layer `layer`: at point `index` of the curve, or a
/// fraction `t` of the way to the next point (linear interpolation; 0 = on the point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursor {
    /// Layer index.
    pub layer: usize,
    /// Plot index in the layer.
    pub plot: usize,
    /// Point index in the [`Curve`] (not the worksheet row; see [`Curve::rows`]).
    pub index: usize,
    /// Fraction of the way to the next point.
    pub t: f64,
}

impl Cursor {
    /// Moves by `n` points (negative = back) on a curve of `len` points, onto a point.
    pub fn step(&mut self, n: isize, len: usize) {
        if len == 0 {
            return;
        }
        let i = self.index as isize;
        // Between two points, one step back lands on the point before.
        let target = if n < 0 && self.t > 0.0 {
            i + 1 + n
        } else {
            i + n
        };
        self.index = target.clamp(0, len as isize - 1) as usize;
        self.t = 0.0;
    }
}

/// Reader and cursor state of one graph view (not saved, no undo).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CursorState {
    /// Current mode.
    pub mode: CursorMode,
    /// Cursors A and B.
    pub cursors: [Option<Cursor>; 2],
    /// The cursor the arrow keys and clicks move (0 = A, 1 = B).
    pub active: usize,
    /// Dragged cursors move continuously between points instead of snapping to them.
    pub interpolate: bool,
    /// Keys go to the cursors: the last click was on this graph.
    pub focused: bool,
    /// The cursor being dragged.
    pub dragging: Option<usize>,
    /// Where the read-out panel was dragged to, relative to its place in the top right corner.
    pub panel_offset: egui::Vec2,
    /// (layer, plot, name) of the curves when last seen, to keep the cursors on their plots
    /// when plots are removed, added or moved (see [`CursorState::follow_curves`]).
    seen: Vec<(usize, usize, String)>,
}

impl CursorState {
    /// Switches to `mode`, or off if `mode` is already on.
    pub fn toggle(&mut self, mode: CursorMode) {
        self.mode = if self.mode == mode {
            CursorMode::Off
        } else {
            mode
        };
        self.focused = self.mode != CursorMode::Off;
        self.dragging = None;
    }

    /// Leaves the reader or cursor mode (the cursors are kept for next time). Returns `false`
    /// if neither was on.
    pub fn leave(&mut self) -> bool {
        let on = self.mode != CursorMode::Off;
        self.mode = CursorMode::Off;
        self.dragging = None;
        on
    }

    /// Keeps the cursors on their plots when the curve list changed since the last call
    /// (a plot was removed, added, moved to another layer, or undone): a cursor follows its
    /// plot by name, preferring the same layer. Cursors whose plot is gone (removed or hidden)
    /// or whose point no longer exists are dropped.
    pub fn follow_curves(&mut self, curves: &[Curve]) {
        let now: Vec<(usize, usize, String)> = curves
            .iter()
            .map(|c| (c.layer, c.plot, c.name.clone()))
            .collect();
        // Only names changed (a plot renamed): the positions still name the same plots.
        let renamed = self.seen.len() == now.len()
            && self
                .seen
                .iter()
                .zip(&now)
                .all(|(a, b)| (a.0, a.1) == (b.0, b.1));
        if !self.seen.is_empty() && self.seen != now {
            for slot in &mut self.cursors {
                let Some(c) = slot else { continue };
                let Some((_, _, name)) = self
                    .seen
                    .iter()
                    .find(|(l, p, _)| *l == c.layer && *p == c.plot)
                else {
                    continue;
                };
                let moved = curves
                    .iter()
                    .find(|k| k.layer == c.layer && &k.name == name)
                    .or_else(|| curves.iter().find(|k| &k.name == name));
                match moved {
                    Some(k) => (c.layer, c.plot) = (k.layer, k.plot),
                    None if renamed => {}
                    None => *slot = None,
                }
            }
        }
        for slot in &mut self.cursors {
            if let Some(c) = slot
                && curve_of(curves, c).is_none_or(|ci| c.index >= curves[ci].len())
            {
                *slot = None;
            }
        }
        if self.cursors.iter().all(Option::is_none) {
            self.dragging = None;
        }
        self.seen = now;
    }
}

/// How the X values of a curve are written.
#[derive(Debug, Clone, PartialEq)]
pub enum XKind {
    /// Numbers.
    Number,
    /// Date/time in seconds since 1970-01-01 UTC.
    DateTime,
    /// Category positions 1, 2, … with these names.
    Category(Arc<[String]>),
}

/// The points of one visible plot in row order; rows with a missing X or Y are left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// Layer index.
    pub layer: usize,
    /// Plot index in the layer.
    pub plot: usize,
    /// Plot name.
    pub name: String,
    /// Worksheet row (0-based) of each point.
    pub rows: Vec<usize>,
    /// X values.
    pub x: Vec<f64>,
    /// Y values.
    pub y: Vec<f64>,
    /// How X values are written.
    pub x_kind: XKind,
    /// Page positions of the drawn points, made on first use (see [`page_points`]).
    page: PageCache,
}

/// The drawn points of a curve on the page, for fast nearest-point searches.
struct PagePoints {
    /// Point index and page position of every drawn point, in point order.
    pts: Vec<(usize, Point)>,
    /// 1 if the page X never decreases along `pts`, -1 if it never increases, 0 otherwise.
    dir: f64,
}

impl PagePoints {
    /// The entries that can hold the point or segment nearest to `p`: every other point and
    /// segment is strictly farther than the nearest point among them. With monotone page X a
    /// binary search and a short scan outwards; otherwise all.
    fn window(&self, p: Point) -> std::ops::RangeInclusive<usize> {
        let n = self.pts.len();
        if self.dir == 0.0 || n == 0 {
            return 0..=n.saturating_sub(1);
        }
        let key = |k: usize| self.dir * self.pts[k].1.x;
        let px = self.dir * p.x;
        let start = self
            .pts
            .partition_point(|(_, q)| self.dir * q.x < px)
            .min(n - 1);
        let mut best = f64::INFINITY;
        let mut hi = start;
        loop {
            let dx = key(hi) - px;
            if dx > 0.0 && dx * dx > best {
                break;
            }
            best = best.min((self.pts[hi].1 - p).hypot2());
            if hi + 1 == n {
                break;
            }
            hi += 1;
        }
        let mut lo = start;
        while lo > 0 {
            lo -= 1;
            let dx = px - key(lo);
            if dx * dx > best {
                break;
            }
            best = best.min((self.pts[lo].1 - p).hypot2());
        }
        lo..=hi
    }
}

/// Cache of a curve's [`PagePoints`] with the axis mappings and length they were made for.
/// It never takes part in comparisons, and a clone starts empty.
#[derive(Default)]
struct PageCache(std::sync::Mutex<Option<PageEntry>>);

/// X and Y mapping, number of points, and the page points made with them.
type PageEntry = (
    novaplot_plot::scene::AxisMap,
    novaplot_plot::scene::AxisMap,
    usize,
    Arc<PagePoints>,
);

impl Clone for PageCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for PageCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for PageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PageCache")
    }
}

/// The page points of curve `c` drawn in layer geometry `g`, computed once per geometry.
fn page_points(c: &Curve, g: &LayerGeometry) -> Arc<PagePoints> {
    let mut slot = c
        .page
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((x, y, n, p)) = slot.as_ref()
        && *x == g.x
        && *y == g.y
        && *n == c.len()
    {
        return p.clone();
    }
    let pts: Vec<(usize, Point)> = (0..c.len())
        .filter_map(|i| Some((i, page_point(g, c.x[i], c.y[i])?)))
        .collect();
    let dir = if pts.windows(2).all(|w| w[0].1.x <= w[1].1.x) {
        1.0
    } else if pts.windows(2).all(|w| w[0].1.x >= w[1].1.x) {
        -1.0
    } else {
        0.0
    };
    let p = Arc::new(PagePoints { pts, dir });
    *slot = Some((g.x.clone(), g.y.clone(), c.len(), p.clone()));
    p
}

impl Curve {
    /// Number of points.
    pub fn len(&self) -> usize {
        self.x.len()
    }

    /// `true` if the curve has no points.
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    /// Data coordinates of a cursor at point `index` plus fraction `t` to the next point.
    pub fn at(&self, index: usize, t: f64) -> Option<(f64, f64)> {
        let (x0, y0) = (*self.x.get(index)?, self.y[index]);
        match self.x.get(index + 1) {
            Some(&x1) if t > 0.0 => {
                let y1 = self.y[index + 1];
                Some((x0 + t * (x1 - x0), y0 + t * (y1 - y0)))
            }
            _ => Some((x0, y0)),
        }
    }

    /// `x` as text: a number, a date or a category name.
    pub fn format_x(&self, x: f64) -> String {
        match &self.x_kind {
            XKind::Number => format_number(x),
            XKind::DateTime if x.is_finite() => {
                novaplot_data::time::format_iso8601((x * 1e9).round() as i64)
            }
            XKind::DateTime => format_number(x),
            XKind::Category(names) => {
                let i = x.round();
                match names.get((i as usize).wrapping_sub(1)) {
                    Some(name) if (x - i).abs() < 1e-9 => name.clone(),
                    _ => format_number(x),
                }
            }
        }
    }
}

/// The curves of all visible plots of `graph`. Text X columns become category positions
/// 1, 2, … numbered per layer in order of first appearance, as the scene draws them.
pub fn curves(graph: &Graph, data: &dyn DataSource) -> Vec<Curve> {
    let objects = crate::graph_view::ObjectNames::new(graph, data);
    let mut out = Vec::new();
    for (li, layer) in graph.layers.iter().enumerate() {
        let mut names: Vec<String> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let first = out.len();
        for (pi, plot) in layer.plots.iter().enumerate() {
            if !plot.visible {
                continue;
            }
            let y = data
                .values(&plot.source, &plot.y_column)
                .unwrap_or_else(|| Arc::from([]));
            let (x, kind): (Vec<f64>, XKind) = match data.texts(plot.x_sheet(), &plot.x_column) {
                Some(texts) => {
                    let x = texts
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
                    (x, XKind::Category(Arc::from([])))
                }
                None => {
                    let x = data
                        .values(plot.x_sheet(), &plot.x_column)
                        .map_or_else(Vec::new, |v| v.to_vec());
                    let kind = if data.is_datetime(plot.x_sheet(), &plot.x_column) {
                        XKind::DateTime
                    } else {
                        XKind::Number
                    };
                    (x, kind)
                }
            };
            let mut c = Curve {
                layer: li,
                plot: pi,
                name: objects.label(&novaplot_core::props::ObjectPath::parse(&format!(
                    "layer:{li}/plot:{pi}"
                ))),
                rows: Vec::new(),
                x: Vec::new(),
                y: Vec::new(),
                x_kind: kind,
                page: PageCache::default(),
            };
            for (row, (&xv, &yv)) in x.iter().zip(y.iter()).enumerate() {
                if xv.is_finite() && yv.is_finite() {
                    c.rows.push(row);
                    c.x.push(xv);
                    c.y.push(yv);
                }
            }
            out.push(c);
        }
        let names: Arc<[String]> = names.into();
        for c in &mut out[first..] {
            if let XKind::Category(n) = &mut c.x_kind {
                *n = names.clone();
            }
        }
    }
    out
}

/// The curves of `graph`, cached in egui memory under `id` until `revision` changes.
pub(crate) fn cached_curves(
    ctx: &egui::Context,
    id: Id,
    revision: u64,
    graph: &Graph,
    data: &novaplot_session::Project,
) -> Arc<Vec<Curve>> {
    type Entry = ((u64, usize), Arc<Vec<Curve>>);
    let key = (revision, std::ptr::from_ref(graph).addr());
    if let Some((k, c)) = ctx.data(|d| d.get_temp::<Entry>(id))
        && k == key
    {
        return c;
    }
    let mut resolved = curves(graph, data);
    for curve in &mut resolved {
        let source = &graph.layers[curve.layer].plots[curve.plot].source;
        if let Some((_, Some(rows))) = data.source_rows(source) {
            for row in &mut curve.rows {
                *row = rows[*row];
            }
        }
    }
    let c = Arc::new(resolved);
    ctx.data_mut(|d| d.insert_temp::<Entry>(id, (key, c.clone())));
    c
}

/// The layers drawn on the plot area under `p` (page points): the topmost layer containing it
/// and the layers sharing its area (double-Y).
pub fn area_layers(layers: &[LayerGeometry], p: Point) -> Vec<usize> {
    let Some(top) = layers.iter().rposition(|g| g.rect.contains(p)) else {
        return Vec::new();
    };
    let rect = layers[top].rect;
    (0..layers.len())
        .filter(|&i| layers[i].rect == rect)
        .collect()
}

/// Page position of a data point, if it is drawn (inside the axis ranges, not in a break).
fn page_point(g: &LayerGeometry, x: f64, y: f64) -> Option<Point> {
    if !(g.x.shows(x) && g.y.shows(y)) {
        return None;
    }
    let p = Point::new(g.x.to_pt(x), g.y.to_pt(y));
    (p.x.is_finite() && p.y.is_finite()).then_some(p)
}

/// Page positions of the drawn points of curve `c` that belong to worksheet rows `rows`
/// (ascending), at most `max` of them.
pub fn row_points(c: &Curve, g: &LayerGeometry, rows: &[usize], max: usize) -> Vec<Point> {
    c.rows
        .iter()
        .enumerate()
        .filter(|(_, r)| rows.binary_search(r).is_ok())
        .filter_map(|(i, _)| page_point(g, c.x[i], c.y[i]))
        .take(max)
        .collect()
}

/// The data points inside `rect` (page points): for every curve with a drawn point in it,
/// its index in `curves` and the worksheet rows of those points (ascending). What a selection
/// box around points picks.
pub fn points_in_rect(
    curves: &[Curve],
    layers: &[LayerGeometry],
    rect: novaplot_render::kurbo::Rect,
) -> Vec<(usize, Vec<usize>)> {
    let rect = rect.abs();
    curves
        .iter()
        .enumerate()
        .filter_map(|(ci, c)| {
            let g = layers.get(c.layer)?;
            let mut rows: Vec<usize> = page_points(c, g)
                .pts
                .iter()
                .filter(|(_, p)| rect.contains(*p))
                .map(|(i, _)| c.rows[*i])
                .collect();
            rows.sort_unstable();
            rows.dedup();
            (!rows.is_empty()).then_some((ci, rows))
        })
        .collect()
}

/// A position on a curve found by [`snap`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Index into the curve list.
    pub curve: usize,
    /// Point index.
    pub index: usize,
    /// Fraction of the way to the next point (only with interpolation).
    pub t: f64,
    /// Page position.
    pub pt: Point,
}

impl Hit {
    /// A cursor at this position.
    pub fn cursor(&self, curves: &[Curve]) -> Cursor {
        let c = &curves[self.curve];
        Cursor {
            layer: c.layer,
            plot: c.plot,
            index: self.index,
            t: self.t,
        }
    }
}

/// The nearest drawn point of curve `ci` to `p` (page points), or with `interpolate` the
/// nearest position on a segment between two drawn points; with its squared distance.
pub fn nearest_on(
    curves: &[Curve],
    ci: usize,
    layers: &[LayerGeometry],
    p: Point,
    interpolate: bool,
) -> Option<(f64, Hit)> {
    let c = curves.get(ci)?;
    let g = layers.get(c.layer)?;
    // Only the window around `p` can hold the nearest point (curves can have millions).
    let page = page_points(c, g);
    let pts = &page.pts;
    let mut best: Option<(f64, Hit)> = None;
    let mut consider = |d: f64, hit: Hit| {
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, hit));
        }
    };
    for k in page.window(p) {
        let Some(&(i, q)) = pts.get(k) else { continue };
        let next = pts.get(k + 1).filter(|n| n.0 == i + 1).map(|n| n.1);
        let hit = Hit {
            curve: ci,
            index: i,
            t: 0.0,
            pt: q,
        };
        consider((q - p).hypot2(), hit);
        if !interpolate {
            continue;
        }
        let Some(r) = next else {
            continue;
        };
        let v = r - q;
        let len2 = v.hypot2();
        if len2 <= 0.0 {
            continue;
        }
        let s = ((p - q).dot(v) / len2).clamp(0.0, 1.0);
        if s <= 0.0 || s >= 1.0 {
            continue;
        }
        let proj = q + v * s;
        let (x0, x1) = (c.x[i], c.x[i + 1]);
        // Linear in data units along X, so the read-out is a linear interpolation of the data.
        let t = if x1 != x0 {
            ((g.x.from_pt(proj.x) - x0) / (x1 - x0)).clamp(0.0, 1.0)
        } else {
            s
        };
        consider(
            (proj - p).hypot2(),
            Hit {
                index: i,
                t,
                pt: proj,
                ..hit
            },
        );
    }
    best
}

/// The data point nearest to `p` (page points) over the visible plots of the plot area under
/// `p`, in screen distance; `None` outside plot areas.
pub fn snap(curves: &[Curve], layers: &[LayerGeometry], p: Point) -> Option<Hit> {
    let area = area_layers(layers, p);
    (0..curves.len())
        .filter(|&ci| area.contains(&curves[ci].layer))
        .filter_map(|ci| nearest_on(curves, ci, layers, p, false))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| h)
}

/// The point of plot `plot` of layer `layer` nearest to `p` (page points), as a tooltip line:
/// "Point 13: x = 0.6, y = 12.5" (worksheet row numbers from 1); `None` if the plot has no
/// drawn point.
pub fn hover_point(
    curves: &[Curve],
    layers: &[LayerGeometry],
    layer: usize,
    plot: usize,
    p: Point,
) -> Option<String> {
    let ci = curves
        .iter()
        .position(|c| c.layer == layer && c.plot == plot)?;
    let (_, hit) = nearest_on(curves, ci, layers, p, false)?;
    let c = &curves[ci];
    Some(format!(
        "Row {}: x = {}, y = {}",
        c.rows[hit.index] + 1,
        c.format_x(c.x[hit.index]),
        format_number(c.y[hit.index])
    ))
}

/// The point of plot `plot` of layer `layer` nearest to `p` (page points), as (layer, plot,
/// worksheet row): what "Go to row" on a right-clicked point (a peak marker, say) opens.
/// `None` if the plot draws no point.
pub fn point_row(
    curves: &[Curve],
    layers: &[LayerGeometry],
    layer: usize,
    plot: usize,
    p: Point,
) -> Option<(usize, usize, usize)> {
    let ci = curves
        .iter()
        .position(|c| c.layer == layer && c.plot == plot)?;
    let (_, hit) = nearest_on(curves, ci, layers, p, false)?;
    Some((layer, plot, curves[ci].rows[hit.index]))
}

/// The point a cursor is on (or after) as (layer, plot, worksheet row).
fn cursor_row(curves: &[Curve], c: &Cursor) -> Option<(usize, usize, usize)> {
    let row = *curves[curve_of(curves, c)?].rows.get(c.index)?;
    Some((c.layer, c.plot, row))
}

/// Index of the curve of a cursor.
fn curve_of(curves: &[Curve], c: &Cursor) -> Option<usize> {
    curves
        .iter()
        .position(|k| k.layer == c.layer && k.plot == c.plot)
}

/// Value of one cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Plot name.
    pub name: String,
    /// Worksheet row (0-based) of the point the cursor is on or after.
    pub row: usize,
    /// `true` if the cursor lies between two points.
    pub between_points: bool,
    /// Worksheet row (0-based) of the next point when the cursor lies between two points
    /// (rows with missing values in between are not on the curve).
    pub next_row: Option<usize>,
    /// X value.
    pub x: f64,
    /// Y value.
    pub y: f64,
    /// X as text (number, date or category).
    pub x_text: String,
}

impl Reading {
    /// Where the cursor is, e.g. "Measured, row 13" or "Measured, between rows 13 and 17"
    /// (worksheet rows from 1).
    pub fn place(&self) -> String {
        match self.next_row {
            Some(next) => format!(
                "{}, between rows {} and {}",
                self.name,
                self.row + 1,
                next + 1
            ),
            None => format!("{}, row {}", self.name, self.row + 1),
        }
    }
}

/// Differences between the cursors and statistics of the curve between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    /// xB − xA.
    pub dx: f64,
    /// yB − yA.
    pub dy: f64,
    /// Δy/Δx.
    pub slope: f64,
    /// 1/Δx (a frequency when X is time).
    pub freq: f64,
    /// Mean Y of the points from A to B (inclusive).
    pub mean: f64,
    /// Smallest Y from A to B.
    pub min: f64,
    /// Largest Y from A to B.
    pub max: f64,
    /// Number of points from A to B.
    pub n: usize,
}

/// The read-out of both cursors.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Readout {
    /// Cursor A.
    pub a: Option<Reading>,
    /// Cursor B.
    pub b: Option<Reading>,
    /// Differences and statistics, when both cursors are set.
    pub between: Option<Between>,
    /// X is date/time (Δx in seconds).
    pub x_dates: bool,
}

/// Values of the cursors and, when both are set, their differences and the mean, minimum and
/// maximum Y of A's curve between them (the points between the two cursor positions when both
/// are on the same curve, otherwise the points of A's curve with X between xA and xB).
pub fn readout(curves: &[Curve], cursors: &[Option<Cursor>; 2]) -> Readout {
    let read = |c: &Option<Cursor>| -> Option<(Reading, usize, f64)> {
        let c = (*c)?;
        let ci = curve_of(curves, &c)?;
        let k = &curves[ci];
        let (x, y) = k.at(c.index, c.t)?;
        let between_points = c.t > 0.0 && c.index + 1 < k.len();
        let reading = Reading {
            name: k.name.clone(),
            row: k.rows[c.index],
            between_points,
            next_row: between_points.then(|| k.rows[c.index + 1]),
            x,
            y,
            x_text: k.format_x(x),
        };
        Some((reading, ci, c.index as f64 + c.t))
    };
    let (a, b) = (read(&cursors[0]), read(&cursors[1]));
    let x_dates = a
        .as_ref()
        .or(b.as_ref())
        .is_some_and(|(_, ci, _)| curves[*ci].x_kind == XKind::DateTime);
    let between = match (&a, &b) {
        (Some((ra, ca, pa)), Some((rb, cb, pb))) => {
            let k = &curves[*ca];
            let inside: Vec<f64> = if ca == cb {
                let (lo, hi) = (pa.min(*pb), pa.max(*pb));
                (0..k.len())
                    .filter(|&i| (i as f64) >= lo && (i as f64) <= hi)
                    .map(|i| k.y[i])
                    .collect()
            } else {
                let (lo, hi) = (ra.x.min(rb.x), ra.x.max(rb.x));
                (0..k.len())
                    .filter(|&i| k.x[i] >= lo && k.x[i] <= hi)
                    .map(|i| k.y[i])
                    .collect()
            };
            let n = inside.len();
            let (dx, dy) = (rb.x - ra.x, rb.y - ra.y);
            Some(Between {
                dx,
                dy,
                slope: dy / dx,
                freq: 1.0 / dx,
                mean: if n == 0 {
                    f64::NAN
                } else {
                    inside.iter().sum::<f64>() / n as f64
                },
                min: inside.iter().copied().fold(f64::NAN, f64::min),
                max: inside.iter().copied().fold(f64::NAN, f64::max),
                n,
            })
        }
        _ => None,
    };
    Readout {
        a: a.map(|r| r.0),
        b: b.map(|r| r.0),
        between,
        x_dates,
    }
}

impl Readout {
    /// The read-out as tab-separated text (full precision), for the clipboard.
    pub fn to_tsv(&self) -> String {
        let mut out = String::from("\tX\tY\tPlot\tRow\n");
        for (name, r) in [("A", &self.a), ("B", &self.b)] {
            if let Some(r) = r {
                out.push_str(&format!(
                    "{name}\t{}\t{}\t{}\t{}\n",
                    r.x,
                    r.y,
                    r.name,
                    r.row + 1
                ));
            }
        }
        if let Some(b) = &self.between {
            out.push_str(&format!("Δ\t{}\t{}\n", b.dx, b.dy));
            for (name, v) in [
                ("Δy/Δx", b.slope),
                ("1/Δx", b.freq),
                ("Mean", b.mean),
                ("Min", b.min),
                ("Max", b.max),
            ] {
                out.push_str(&format!("{name}\t\t{v}\n"));
            }
            out.push_str(&format!("N\t\t{}\n", b.n));
        }
        out
    }
}

/// The canvas a [`show`] call draws on and reads input from.
pub(crate) struct Canvas<'a> {
    /// Response of the graph canvas.
    pub resp: &'a Response,
    /// Painter of the canvas.
    pub painter: &'a egui::Painter,
    /// Layer geometry of the drawn scene.
    pub layers: &'a [LayerGeometry],
    /// Screen → page points.
    pub to_pt: &'a dyn Fn(Pos2) -> Point,
    /// Page points → screen.
    pub to_screen: &'a dyn Fn(Point) -> Pos2,
}

/// Which parts of the normal canvas interaction [`show`] took over this frame.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Taken {
    /// Hover highlight and tooltip.
    pub hover: bool,
    /// Click (selection).
    pub click: bool,
    /// Drag (move, pan, drag and drop).
    pub drag: bool,
}

/// Handles reader and cursor input, draws the reader, the cursors and the read-out.
pub(crate) fn show(
    ui: &mut egui::Ui,
    cv: &Canvas,
    curves: &[Curve],
    state: &mut CursorState,
    selection: Option<&ObjectPath>,
    events: &mut Vec<ViewEvent>,
) -> Taken {
    let mut taken = Taken::default();
    if state.mode == CursorMode::Off {
        return taken;
    }
    let canvas = cv.resp.rect;
    // Keys belong to the graph clicked last.
    if ui.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
    {
        state.focused = cv.resp.contains_pointer() && canvas.contains(pos);
    }
    // Cursors follow their plots; those on plots that no longer exist are dropped.
    state.follow_curves(curves);
    if state.mode == CursorMode::Points {
        // Only Esc is handled here; the box and the clicks are in point_select.rs.
        if state.focused
            && !ui.ctx().text_edit_focused()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            state.leave();
        }
        return taken;
    }
    if state.mode == CursorMode::Cursors && state.cursors.iter().all(Option::is_none) {
        place_initial(curves, cv.layers, selection, state);
    }

    if state.focused && !ui.ctx().text_edit_focused() {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            state.leave();
            return taken;
        }
        keys(ui, curves, state);
    }

    let hover = cv
        .resp
        .hover_pos()
        .filter(|_| state.dragging.is_none())
        .map(cv.to_pt);
    let over_area = hover.is_some_and(|p| !area_layers(cv.layers, p).is_empty());
    taken.hover = over_area;

    // Dragging a cursor marker.
    let markers: Vec<Option<Pos2>> = state
        .cursors
        .iter()
        .map(|c| c.and_then(|c| marker_pos(curves, cv, &c)))
        .collect();
    if cv.resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        let grabbed = (0..2)
            .filter_map(|k| markers[k].map(|m| (k, m.distance(origin))))
            .filter(|(_, d)| *d <= GRAB_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = grabbed {
            state.dragging = Some(k);
            state.active = k;
        }
    }
    if let Some(k) = state.dragging {
        taken.drag = true;
        if let (Some(pos), Some(c)) = (ui.input(|i| i.pointer.latest_pos()), state.cursors[k])
            && let Some(ci) = curve_of(curves, &c)
            && let Some((_, hit)) =
                nearest_on(curves, ci, cv.layers, (cv.to_pt)(pos), state.interpolate)
        {
            state.cursors[k] = Some(hit.cursor(curves));
        }
        if !cv.resp.dragged() || cv.resp.drag_stopped() {
            state.dragging = None;
        }
    } else if hover.is_some_and(|p| {
        markers
            .iter()
            .flatten()
            .any(|m| m.distance((cv.to_screen)(p)) <= GRAB_RADIUS)
    }) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    // A click places the active cursor on the nearest point; in reader mode it pins one and
    // the next click pins the other.
    let hit = hover.and_then(|p| snap(curves, cv.layers, p));
    if cv.resp.clicked()
        && let Some(h) = cv
            .resp
            .interact_pointer_pos()
            .and_then(|pos| snap(curves, cv.layers, (cv.to_pt)(pos)))
    {
        taken.click = true;
        let k = state.active;
        state.cursors[k] = Some(h.cursor(curves));
        if state.mode == CursorMode::Reader {
            state.active = 1 - k;
        }
    }
    if cv.resp.double_clicked() && over_area {
        taken.click = true;
        // A double-click on a pinned point opens the worksheet at its row.
        let pinned = cv.resp.interact_pointer_pos().and_then(|pos| {
            (0..2)
                .filter_map(|k| markers[k].map(|m| (k, m.distance(pos))))
                .filter(|(_, d)| *d <= GRAB_RADIUS)
                .min_by(|a, b| a.1.total_cmp(&b.1))
        });
        if let Some((k, _)) = pinned
            && let Some(c) = state.cursors[k]
            && let Some((layer, plot, row)) = cursor_row(curves, &c)
        {
            events.push(ViewEvent::GoToRow { layer, plot, row });
        }
    }

    for k in 0..2 {
        if let Some(c) = state.cursors[k] {
            draw_cursor(cv, curves, &c, k, k == state.active);
        }
    }
    if state.mode == CursorMode::Reader
        && let Some(h) = hit
        && state.dragging.is_none()
    {
        draw_reader(ui, cv, curves, &h);
    }
    if state.cursors.iter().any(Option::is_some) {
        readout_panel(ui, canvas, curves, state, events);
    }
    taken
}

/// Cursors A and B at a quarter and three quarters of the drawn points of the selected plot
/// (or the first plot with points).
fn place_initial(
    curves: &[Curve],
    layers: &[LayerGeometry],
    selection: Option<&ObjectPath>,
    state: &mut CursorState,
) {
    let selected = selection.and_then(|s| {
        let segs = &s.0;
        let layer = segs
            .first()?
            .strip_prefix("layer:")?
            .parse::<usize>()
            .ok()?;
        let plot = segs.get(1)?.strip_prefix("plot:")?.parse::<usize>().ok()?;
        curves
            .iter()
            .position(|c| c.layer == layer && c.plot == plot)
    });
    let Some(ci) = selected.or_else(|| curves.iter().position(|c| !c.is_empty())) else {
        return;
    };
    let c = &curves[ci];
    let Some(g) = layers.get(c.layer) else {
        return;
    };
    let drawn: Vec<usize> = (0..c.len())
        .filter(|&i| page_point(g, c.x[i], c.y[i]).is_some())
        .collect();
    if drawn.is_empty() {
        return;
    }
    for (k, frac) in [(0, 0.25), (1, 0.75)] {
        let i = drawn[((drawn.len() - 1) as f64 * frac).round() as usize];
        state.cursors[k] = Some(Cursor {
            layer: c.layer,
            plot: c.plot,
            index: i,
            t: 0.0,
        });
    }
    state.active = 0;
}

/// Arrow keys move the active cursor by one point (Shift: ten), Tab switches A/B.
fn keys(ui: &egui::Ui, curves: &[Curve], state: &mut CursorState) {
    let (tab, steps) = ui.input_mut(|i| {
        let tab = i.consume_key(Modifiers::NONE, Key::Tab);
        let mut steps = 0;
        for (m, n) in [(Modifiers::SHIFT, BIG_STEP), (Modifiers::NONE, 1)] {
            while i.consume_key(m, Key::ArrowRight) {
                steps += n;
            }
            while i.consume_key(m, Key::ArrowLeft) {
                steps -= n;
            }
        }
        (tab, steps)
    });
    if tab {
        state.active = 1 - state.active;
        // Tab is ours here: undo egui's move of the keyboard focus to the next widget.
        ui.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
    }
    if steps != 0
        && let Some(c) = &mut state.cursors[state.active]
        && let Some(ci) = curve_of(curves, c)
    {
        c.step(steps, curves[ci].len());
    }
}

/// Screen position of a cursor, if it is drawn.
fn marker_pos(curves: &[Curve], cv: &Canvas, c: &Cursor) -> Option<Pos2> {
    let k = &curves[curve_of(curves, c)?];
    let (x, y) = k.at(c.index, c.t)?;
    let p = page_point(cv.layers.get(c.layer)?, x, y)?;
    Some((cv.to_screen)(p))
}

/// The plot area of layer `li` on screen.
fn area_rect(cv: &Canvas, li: usize) -> Option<Rect> {
    let r = cv.layers.get(li)?.rect;
    Some(Rect::from_min_max(
        (cv.to_screen)(r.origin()),
        (cv.to_screen)(Point::new(r.x1, r.y1)),
    ))
}

/// Paints `text` in a small box at `pos` (anchored by `align`), kept inside `clip`.
fn tag(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: String,
    color: Color32,
    clip: Rect,
) {
    let galley = painter.layout_no_wrap(text, FontId::monospace(11.0), Color32::WHITE);
    let size = galley.size() + egui::vec2(8.0, 4.0);
    let mut rect = align.anchor_size(pos, size);
    rect = rect.translate(egui::vec2(
        (clip.min.x - rect.min.x).max(0.0) - (rect.max.x - clip.max.x).max(0.0),
        (clip.min.y - rect.min.y).max(0.0) - (rect.max.y - clip.max.y).max(0.0),
    ));
    painter.rect_filled(rect, 3.0, color.gamma_multiply(0.92));
    painter.galley(rect.min + egui::vec2(4.0, 2.0), galley, Color32::WHITE);
}

fn draw_cursor(cv: &Canvas, curves: &[Curve], c: &Cursor, k: usize, active: bool) {
    let (Some(pos), Some(area)) = (marker_pos(curves, cv, c), area_rect(cv, c.layer)) else {
        return;
    };
    let color = theme::CURSOR_COLORS[k];
    let painter = cv.painter.with_clip_rect(area.intersect(cv.resp.rect));
    let line = Stroke::new(if active { 1.5 } else { 1.0 }, color);
    painter.line_segment(
        [Pos2::new(pos.x, area.min.y), Pos2::new(pos.x, area.max.y)],
        line,
    );
    painter.extend(Shape::dashed_line(
        &[Pos2::new(area.min.x, pos.y), Pos2::new(area.max.x, pos.y)],
        Stroke::new(1.0, color.gamma_multiply(0.7)),
        5.0,
        4.0,
    ));
    painter.circle(
        pos,
        if active { 6.0 } else { 5.0 },
        color.gamma_multiply(0.25),
        Stroke::new(2.0, color),
    );
    let name = ["A", "B"][k];
    tag(
        &painter,
        Pos2::new(pos.x + 3.0, area.min.y + 2.0),
        Align2::LEFT_TOP,
        name.to_owned(),
        color,
        area,
    );
}

/// Crosshair, marker and values of the point under the pointer.
fn draw_reader(ui: &egui::Ui, cv: &Canvas, curves: &[Curve], h: &Hit) {
    let c = &curves[h.curve];
    let Some(area) = area_rect(cv, c.layer) else {
        return;
    };
    let pos = (cv.to_screen)(h.pt);
    let accent = ui.visuals().selection.stroke.color;
    let ink = ui.visuals().strong_text_color();
    let painter = cv.painter.with_clip_rect(area.intersect(cv.resp.rect));
    let stroke = Stroke::new(1.0, ink.gamma_multiply(0.5));
    painter.extend(Shape::dashed_line(
        &[Pos2::new(pos.x, area.min.y), Pos2::new(pos.x, area.max.y)],
        stroke,
        4.0,
        3.0,
    ));
    painter.extend(Shape::dashed_line(
        &[Pos2::new(area.min.x, pos.y), Pos2::new(area.max.x, pos.y)],
        stroke,
        4.0,
        3.0,
    ));
    painter.circle_stroke(pos, 5.0, Stroke::new(2.0, accent));
    let text = format!(
        "{}  (row {})\nX = {}\nY = {}",
        c.name,
        c.rows[h.index] + 1,
        c.format_x(c.x[h.index]),
        format_number(c.y[h.index])
    );
    tag(
        &cv.painter.with_clip_rect(cv.resp.rect),
        pos + egui::vec2(10.0, -10.0),
        Align2::LEFT_BOTTOM,
        text,
        theme::READER_TAG,
        cv.resp.rect,
    );
}

/// The read-out in the top right corner of the canvas.
fn readout_panel(
    ui: &mut egui::Ui,
    canvas: Rect,
    curves: &[Curve],
    state: &mut CursorState,
    events: &mut Vec<ViewEvent>,
) {
    let r = readout(curves, &state.cursors);
    let id = Id::new(("cursor_readout", canvas.min.x as i32, canvas.min.y as i32));
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .current_pos(canvas.right_top() + egui::vec2(-10.0, 10.0) + state.panel_offset)
        .movable(true)
        .fade_in(false)
        .constrain_to(canvas)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new("Cursors").strong()).selectable(false));
                    ui.weak(if state.mode == CursorMode::Reader {
                        "click: pin · double-click: go to row · Esc: leave"
                    } else {
                        "drag · arrow keys · Tab: A/B · Esc"
                    })
                    .on_hover_text("Drag a cursor along its curve, or move the active one point by point with the arrow keys (Shift: 10 points). Tab switches between A and B. Esc leaves the cursor mode. Drag the panel by its title to move it.");
                });
                egui::Grid::new(id.with("grid"))
                    .num_columns(3)
                    .spacing([12.0, 2.0])
                    .show(ui, |ui| {
                        ui.label("");
                        ui.weak("X");
                        ui.weak("Y");
                        ui.end_row();
                        for (k, reading) in [&r.a, &r.b].into_iter().enumerate() {
                            let Some(v) = reading else { continue };
                            let mut name = egui::RichText::new(["A", "B"][k])
                                .strong()
                                .color(theme::CURSOR_COLORS[k]);
                            if k == state.active {
                                name = name.underline();
                            }
                            if ui.label(name).on_hover_text(v.place()).clicked() {
                                state.active = k;
                            }
                            ui.monospace(&v.x_text);
                            ui.monospace(format_number(v.y));
                            ui.end_row();
                        }
                        if let Some(b) = &r.between {
                            let unit = if r.x_dates { " s" } else { "" };
                            ui.label("Δ").on_hover_text("B − A");
                            ui.monospace(format!("{}{unit}", format_number(b.dx)));
                            ui.monospace(format_number(b.dy));
                            ui.end_row();
                            for (name, tip, v) in [
                                ("Δy/Δx", "Slope between the cursors.", b.slope),
                                ("1/Δx", "Inverse of Δx, e.g. a frequency when X is time.", b.freq),
                                ("Mean", "Mean Y of the curve between A and B (points from A to B, inclusive).", b.mean),
                                ("Min", "Smallest Y of the curve between A and B.", b.min),
                                ("Max", "Largest Y of the curve between A and B.", b.max),
                            ] {
                                ui.label(name).on_hover_text(tip);
                                ui.label("");
                                ui.monospace(format_number(v));
                                ui.end_row();
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    if ui
                        .small_button("Copy values")
                        .on_hover_text("Copy the read-out as tab-separated text (full precision), e.g. to paste into a worksheet.")
                        .clicked()
                    {
                        ui.ctx().copy_text(r.to_tsv());
                    }
                    ui.checkbox(&mut state.interpolate, "Interpolate")
                        .on_hover_text("Dragged cursors move continuously along the line between points (linear interpolation) instead of snapping to points.");
                    ui.menu_button("Reference line", |ui| {
                        for (k, reading) in [&r.a, &r.b].into_iter().enumerate() {
                            let (Some(v), Some(c)) = (reading, state.cursors[k]) else {
                                continue;
                            };
                            let name = ["A", "B"][k];
                            for (axis, what, value, text) in [
                                (ReferenceAxis::X, "Vertical", v.x, v.x_text.clone()),
                                (ReferenceAxis::Y, "Horizontal", v.y, format_number(v.y)),
                            ] {
                                if ui
                                    .button(format!("{what} line at {name} ({text})"))
                                    .on_hover_text("Add a reference line to the layer of this cursor (part of the figure; undo removes it).")
                                    .clicked()
                                {
                                    events.push(ViewEvent::AddReference {
                                        layer: c.layer,
                                        axis,
                                        value,
                                    });
                                    ui.close();
                                }
                            }
                        }
                    });
                    ui.menu_button("Go to row", |ui| {
                        for (k, reading) in [&r.a, &r.b].into_iter().enumerate() {
                            let (Some(v), Some(c)) = (reading, state.cursors[k]) else {
                                continue;
                            };
                            let Some((layer, plot, row)) = cursor_row(curves, &c) else {
                                continue;
                            };
                            if ui
                                .button(format!("{}: {}", ["A", "B"][k], v.place()))
                                .on_hover_text("Open the worksheet of this plot with the row of the point selected. Double-clicking the pinned point does the same.")
                                .clicked()
                            {
                                events.push(ViewEvent::GoToRow { layer, plot, row });
                                ui.close();
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    for event in annotation_buttons(ui, &r, &state.cursors) {
                        events.push(event);
                    }
                });
            });
        });
    // Dragging the panel (e.g. off the graph title) moves it for as long as the view lives.
    if area.response.dragged() {
        state.panel_offset += area.response.drag_delta();
    }
}

/// The annotation a read-out button adds: a callout at cursor A (`Some(0)`) or B (`Some(1)`),
/// or a dimension line from A to B (`None`). The points are anchored to the data, so the
/// annotation follows the cursor positions when the axes change.
pub fn cursor_annotation(
    r: &Readout,
    cursors: &[Option<Cursor>; 2],
    which: Option<usize>,
) -> Option<Annotation> {
    let point = |k: usize| -> Option<(usize, f64, f64)> {
        let reading = [&r.a, &r.b][k].as_ref()?;
        Some((cursors[k]?.layer, reading.x, reading.y))
    };
    match which {
        Some(k) => {
            let (layer, x, y) = point(k)?;
            let (dx, dy) = CALLOUT_OFFSET;
            Some(Annotation::callout(layer, x, y, "x = {x}, y = {y}", dx, dy))
        }
        None => {
            let ((la, xa, ya), (lb, xb, yb)) = (point(0)?, point(1)?);
            Some(Annotation::new(
                AnnotationKind::Dimension,
                AnchorPoint::data(la, xa, ya),
                AnchorPoint::data(lb, xb, yb),
            ))
        }
    }
}

/// "Label A", "Label B" and "Dimension A–B" buttons of the read-out; returns the events of
/// the clicked one.
fn annotation_buttons(
    ui: &mut egui::Ui,
    r: &Readout,
    cursors: &[Option<Cursor>; 2],
) -> Vec<ViewEvent> {
    let mut out = Vec::new();
    for (which, label, tip) in [
        (
            Some(0),
            "Label A",
            "Add a callout with the X and Y of cursor A to the graph. It stays on the point when the axes change; double-click it to edit the text.",
        ),
        (
            Some(1),
            "Label B",
            "Add a callout with the X and Y of cursor B to the graph.",
        ),
        (
            None,
            "Dimension A–B",
            "Add a dimension line from cursor A to cursor B labelled with Δx and Δy (part of the figure; undo removes it).",
        ),
    ] {
        let a = cursor_annotation(r, cursors, which);
        let clicked = ui
            .add_enabled(a.is_some(), egui::Button::new(label).small())
            .on_hover_text(tip)
            .on_disabled_hover_text("Place the cursor(s) first.")
            .clicked();
        if clicked && let Some(a) = a {
            out.push(ViewEvent::AddAnnotation(a));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readout_buttons_make_data_anchored_annotations() {
        let c = curve(&[0.0, 1.0, 2.0], &[5.0, 6.0, 9.0]);
        let cursors = [at(0, 0.0), at(2, 0.0)];
        let r = readout(&[c], &cursors);
        let a = cursor_annotation(&r, &cursors, Some(1)).unwrap();
        assert_eq!(a.kind, AnnotationKind::Callout);
        assert_eq!((a.start.x, a.start.y), (2.0, 9.0));
        assert_eq!(a.start.coords, novaplot_plot::Coords::Data);
        let d = cursor_annotation(&r, &cursors, None).unwrap();
        assert_eq!(d.kind, AnnotationKind::Dimension);
        assert_eq!(
            (d.start.x, d.start.y, d.end.x, d.end.y),
            (0.0, 5.0, 2.0, 9.0)
        );
        // Without cursor B there is no dimension line.
        let one = [cursors[0], None];
        let r = readout(&[curve(&[0.0], &[1.0])], &one);
        assert!(cursor_annotation(&r, &one, None).is_none());
        assert!(cursor_annotation(&r, &one, Some(0)).is_some());
    }

    #[test]
    fn cursors_follow_their_plot_when_an_earlier_plot_is_removed() {
        let mut project = novaplot_session::Project::demo();
        let mut state = CursorState::default();
        let cs = curves(&project.graphs[0], &project);
        assert!(cs.len() >= 2, "demo graph has two plots in layer 0");
        let name = cs[1].name.clone();
        state.cursors = [
            Some(Cursor {
                layer: 0,
                plot: 1,
                index: 2,
                t: 0.0,
            }),
            Some(Cursor {
                layer: 0,
                plot: 0,
                index: 1,
                t: 0.0,
            }),
        ];
        state.follow_curves(&cs);
        // Delete plot 0: cursor A stays on its plot (now plot 0), cursor B is dropped.
        project.graphs[0].layers[0].plots.remove(0);
        let cs = curves(&project.graphs[0], &project);
        state.follow_curves(&cs);
        let a = state.cursors[0].expect("cursor A kept");
        assert_eq!((a.layer, a.plot), (0, 0));
        assert_eq!(cs[curve_of(&cs, &a).unwrap()].name, name);
        assert!(state.cursors[1].is_none());
    }

    #[test]
    fn cursors_stay_on_a_renamed_plot() {
        let mut project = novaplot_session::Project::demo();
        let mut state = CursorState::default();
        state.cursors[0] = Some(Cursor {
            layer: 0,
            plot: 1,
            index: 2,
            t: 0.0,
        });
        state.follow_curves(&curves(&project.graphs[0], &project));
        project.graphs[0].layers[0].plots[1].name = "Renamed".into();
        state.follow_curves(&curves(&project.graphs[0], &project));
        let a = state.cursors[0].expect("cursor kept on the renamed plot");
        assert_eq!((a.layer, a.plot, a.index), (0, 1, 2));
        // Reordered plots (same positions, names swapped) are still followed by name.
        project.graphs[0].layers[0].plots.swap(0, 1);
        state.follow_curves(&curves(&project.graphs[0], &project));
        let a = state.cursors[0].expect("cursor follows the moved plot");
        assert_eq!((a.layer, a.plot), (0, 0));
    }

    fn curve(x: &[f64], y: &[f64]) -> Curve {
        Curve {
            layer: 0,
            plot: 0,
            name: "y".into(),
            rows: (0..x.len()).collect(),
            x: x.to_vec(),
            y: y.to_vec(),
            x_kind: XKind::Number,
            page: PageCache::default(),
        }
    }

    /// The nearest point or segment by a full scan (as `nearest_on` did before the window).
    fn nearest_by_scan(
        c: &Curve,
        g: &LayerGeometry,
        p: Point,
        interpolate: bool,
    ) -> Option<(f64, usize, f64)> {
        let mut best: Option<(f64, usize, f64)> = None;
        for i in 0..c.len() {
            let Some(q) = page_point(g, c.x[i], c.y[i]) else {
                continue;
            };
            let mut consider = |d: f64, t: f64| {
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, i, t));
                }
            };
            consider((q - p).hypot2(), 0.0);
            let Some(r) = (interpolate && i + 1 < c.len())
                .then(|| page_point(g, c.x[i + 1], c.y[i + 1]))
                .flatten()
            else {
                continue;
            };
            let v = r - q;
            let s = ((p - q).dot(v) / v.hypot2()).clamp(0.0, 1.0);
            if v.hypot2() > 0.0 && s > 0.0 && s < 1.0 {
                let proj = q + v * s;
                let (x0, x1) = (c.x[i], c.x[i + 1]);
                let t = if x1 != x0 {
                    ((g.x.from_pt(proj.x) - x0) / (x1 - x0)).clamp(0.0, 1.0)
                } else {
                    s
                };
                consider((proj - p).hypot2(), t);
            }
        }
        best
    }

    #[test]
    fn windowed_nearest_matches_a_full_scan() {
        let project = novaplot_session::Project::demo();
        let built = novaplot_plot::build_scene(
            &project.graphs[0],
            &project,
            &novaplot_plot::SceneOptions::default(),
        );
        let g = &built.layers[0];
        let n = 2000;
        let xs: Vec<f64> = (0..n).map(|i| f64::from(i) * 12.0 / f64::from(n)).collect();
        let noisy: Vec<f64> = (0..n)
            .map(|i| 60.0 * (f64::from(i) * 0.37).sin() * (f64::from(i) * 0.011).cos())
            .collect();
        // Sorted X, X with a duplicate run, reversed (descending) X, and unsorted X.
        let mut runs = xs.clone();
        runs[500..520].fill(xs[500]);
        let rev: Vec<f64> = xs.iter().rev().copied().collect();
        let shuffled: Vec<f64> = (0..n)
            .map(|i| xs[(i as usize * 7919) % n as usize])
            .collect();
        let r = g.rect;
        for x in [&xs, &runs, &rev, &shuffled] {
            let c = curve(x, &noisy);
            let cs = [c];
            for k in 0..60 {
                let f = f64::from(k) / 59.0;
                let p = Point::new(
                    r.x0 - 20.0 + (r.width() + 40.0) * f,
                    r.y0 + r.height() * (0.5 + 0.6 * (f * 13.0).sin()),
                );
                for interpolate in [false, true] {
                    let want = nearest_by_scan(&cs[0], g, p, interpolate);
                    let got = nearest_on(&cs, 0, &built.layers, p, interpolate)
                        .map(|(d, h)| (d, h.index, h.t));
                    assert_eq!(got, want, "{p:?} interpolate {interpolate}");
                }
            }
        }
    }

    fn at(index: usize, t: f64) -> Option<Cursor> {
        Some(Cursor {
            layer: 0,
            plot: 0,
            index,
            t,
        })
    }

    #[test]
    fn hover_point_names_the_nearest_point_of_the_hovered_plot() {
        let project = novaplot_session::Project::demo();
        let graph = &project.graphs[0];
        let built = novaplot_plot::build_scene(
            graph,
            &project,
            &novaplot_plot::SceneOptions::for_pixels_per_pt(1.0),
        );
        let layers = &built.layers;
        let cs = curves(graph, &project);
        // Plot 1 (Measured, every 4th row): its point 5 is row 21.
        let c = &cs[1];
        let p = page_point(&layers[0], c.x[5], c.y[5]).unwrap();
        let text = hover_point(&cs, layers, 0, 1, Point::new(p.x + 0.5, p.y + 0.5)).unwrap();
        assert!(text.starts_with("Row 21: x = 1, y = "), "{text}");
        assert!(hover_point(&cs, layers, 0, 9, p).is_none());
    }

    #[test]
    fn readout_differences_slope_and_statistics() {
        let c = curve(&[0.0, 1.0, 2.0, 3.0, 4.0], &[1.0, 3.0, 2.0, 7.0, 5.0]);
        let r = readout(&[c], &[at(1, 0.0), at(3, 0.0)]);
        let b = r.between.unwrap();
        assert_eq!((b.dx, b.dy), (2.0, 4.0));
        assert_eq!(b.slope, 2.0);
        assert_eq!(b.freq, 0.5);
        assert_eq!(b.n, 3);
        assert_eq!(b.mean, 4.0);
        assert_eq!((b.min, b.max), (2.0, 7.0));
        // Cursors in reverse order: same statistics, negated differences.
        let c = curve(&[0.0, 1.0, 2.0, 3.0, 4.0], &[1.0, 3.0, 2.0, 7.0, 5.0]);
        let r = readout(&[c], &[at(3, 0.0), at(1, 0.0)]);
        let b = r.between.unwrap();
        assert_eq!((b.dx, b.dy, b.mean, b.n), (-2.0, -4.0, 4.0, 3));
        let tsv = r.to_tsv();
        assert!(tsv.contains("A\t3\t7\ty\t4\n"), "{tsv}");
        assert!(tsv.contains("Δ\t-2\t-4\n"), "{tsv}");
        assert!(tsv.contains("Mean\t\t4\n"), "{tsv}");
    }

    #[test]
    fn interpolated_cursor_reads_between_points() {
        let c = curve(&[0.0, 10.0, 20.0], &[0.0, 100.0, 50.0]);
        let r = readout(&[c], &[at(0, 0.25), at(1, 0.5)]);
        let a = r.a.unwrap();
        assert_eq!((a.x, a.y), (2.5, 25.0));
        assert!(a.between_points);
        let b = r.b.unwrap();
        assert_eq!((b.x, b.y), (15.0, 75.0));
        // Only the point at index 1 lies between 0.25 and 1.5.
        let s = r.between.unwrap();
        assert_eq!((s.n, s.mean), (1, 100.0));
        assert_eq!(s.slope, 50.0 / 12.5);
    }

    #[test]
    fn a_cursor_between_points_names_the_rows_of_both_points() {
        // Rows 1 and 2 have missing values: the points are rows 0, 3 and 4.
        let mut c = curve(&[0.0, 10.0, 20.0], &[0.0, 100.0, 50.0]);
        c.rows = vec![0, 3, 4];
        let r = readout(&[c], &[at(0, 0.5), at(2, 0.0)]);
        assert_eq!(r.a.unwrap().place(), "y, between rows 1 and 4");
        assert_eq!(r.b.unwrap().place(), "y, row 5");
    }

    #[test]
    fn stepping_moves_by_points_and_stops_at_the_ends() {
        let mut c = at(2, 0.0).unwrap();
        c.step(1, 5);
        assert_eq!(c.index, 3);
        c.step(10, 5);
        assert_eq!(c.index, 4);
        c.step(-1, 5);
        assert_eq!(c.index, 3);
        // Between points 1 and 2: back goes to 1, forward to 2.
        let mut c = at(1, 0.5).unwrap();
        c.step(-1, 5);
        assert_eq!((c.index, c.t), (1, 0.0));
        let mut c = at(1, 0.5).unwrap();
        c.step(1, 5);
        assert_eq!((c.index, c.t), (2, 0.0));
        c.step(-10, 5);
        assert_eq!(c.index, 0);
    }

    #[test]
    fn x_text_for_dates_and_categories() {
        let mut c = curve(&[0.0], &[0.0]);
        c.x_kind = XKind::DateTime;
        assert_eq!(c.format_x(86_400.0 + 3600.0), "1970-01-02 01:00:00");
        c.x_kind = XKind::Category(Arc::from(["a".to_owned(), "b".to_owned()]));
        assert_eq!(c.format_x(2.0), "b");
        assert_eq!(c.format_x(2.5), "2.5");
    }
}
