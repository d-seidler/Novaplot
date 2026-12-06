//! Layout pass: plot model → [`novaplot_render::Scene`].
//!
//! [`build_scene`] lays out and draws a [`Graph`] in physical units (points, y down, origin at
//! the top-left page corner). Text is measured and shaped by `novaplot-text`, so the screen view
//! and every export backend (SVG, PNG, PDF) share one layout (docs/ARCHITECTURE.md §3).
//!
//! Every primitive carries an [`ObjectId`]; [`BuiltScene::ids`] maps it back to the
//! [`ObjectPath`] of the model object it was drawn for (`layer:0/axes/bottom/labels`,
//! `layer:0/plot:1`, `layer:0/ref:0`, `title`, `text:0`, …), for hit testing and selection.
//!
//! Data is read through the [`DataSource`] trait, so this crate does not depend on the session.

mod annotations;
mod axes;
mod bins2d;
mod colorbar;
mod contour;
pub use contour::grid_contour_lines;
mod envelope;
mod image;
mod legend;
pub use legend::legend_sample;
mod parallel;
mod pie;
mod plots;
mod polar;
mod polar_map;
mod radar;
mod row_fragments;
mod smith;
mod stat;
mod stat_charts;
mod stock;
mod ternary;
mod three_d;
mod vector;
mod waterfall;
mod windrose;

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Shape, Stroke};
use novaplot_render::peniko::Color;
use novaplot_render::{FillPath, ObjectId, Primitive, Scene, StrokePath};
use novaplot_text::{Anchor, HAlign, TextStyle};

use crate::annotation::{Annotation, ZOrder};
use crate::axis::AxisSide;
use crate::graph::{Graph, TextLabel};
use crate::style::{Font, LineStyle};

pub use annotations::resolve_point;
pub use axes::{AxisMap, MapBreak, generated_axis_title};
pub use plots::decimate;
pub use polar::{ARC_STEP, PolarMap};
pub use polar_map::pole_grid;
pub use ternary::TernaryMap;
pub use three_d::{Projected, ThreeDMap};

/// Access to column data for plots.
pub trait DataSource {
    /// Values of column `column` in workbook `book` as f64 (NaN = missing), or None.
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>>;

    /// Long name and units of the column, for automatic axis titles and legend entries.
    fn label(&self, _book: &str, _column: &str) -> Option<(String, String)> {
        None
    }

    /// Row texts of a text or categorical column (missing = empty), or None for other columns.
    /// An X column with texts makes the bottom axis a category axis.
    fn texts(&self, _book: &str, _column: &str) -> Option<Arc<[String]>> {
        None
    }

    /// `true` for date/time columns (values are seconds since 1970-01-01 UTC). Linear axes
    /// whose plots all use date/time columns get calendar ticks and date labels.
    fn is_datetime(&self, _book: &str, _column: &str) -> bool {
        false
    }
}

/// Options of a layout pass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneOptions {
    /// Width of one decimation column in points, usually the size of one screen or export pixel.
    /// Lines with far more points than columns keep only the first, lowest, highest and last
    /// point per column, and dense scatter plots are thinned. `None` = full resolution.
    pub decimate_px_width: Option<f64>,
    /// List hidden plots in the legend too, greyed (the interactive view, where a click on
    /// an entry's sample shows the plot again). Exports leave this off.
    pub legend_lists_hidden: bool,
    /// Layer and plot whose rendered data points are needed for interactive picking.
    pub pick_plot: Option<(usize, usize)>,
    /// Sorted source point indices whose symbols on the picked plot are drawn lighter.
    pub dimmed_pick_points: Vec<usize>,
    /// Source row indices (sorted within each layer and plot) for an interactive foreground redraw.
    pub front_rows: Vec<(usize, usize, Vec<usize>)>,
}

impl SceneOptions {
    /// Options for drawing at `pixels_per_pt` device pixels per point (e.g. on screen).
    pub fn for_pixels_per_pt(pixels_per_pt: f64) -> Self {
        Self {
            decimate_px_width: (pixels_per_pt.is_finite() && pixels_per_pt > 0.0)
                .then(|| 1.0 / pixels_per_pt),
            legend_lists_hidden: false,
            pick_plot: None,
            dimmed_pick_points: Vec::new(),
            front_rows: Vec::new(),
        }
    }
}

/// Geometry of a drawn layer, for interaction (pan, zoom, picking data coordinates).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerGeometry {
    /// Plot area in points.
    pub rect: Rect,
    /// Horizontal mapping (bottom axis) with the range actually used.
    pub x: AxisMap,
    /// Vertical mapping (the layer's Y axis) with the range actually used.
    pub y: AxisMap,
    /// Layer index and axis whose `min`/`max` set the X range (another layer when X is linked).
    pub x_axis: (usize, AxisSide),
    /// Layer index and axis whose `min`/`max` set the Y range.
    pub y_axis: (usize, AxisSide),
    /// Spacing of the major X ticks in data units (for formatting values like the labels).
    pub x_step: f64,
    /// Spacing of the major Y ticks in data units.
    pub y_step: f64,
    /// Polar mapping of a layer in polar coordinates (X = angle, Y = radius). `x` and `y` then
    /// only describe the angle and radial ranges, laid along the plot area's edges.
    pub polar: Option<PolarMap>,
    /// Ternary mapping of a layer in ternary coordinates. [`LayerGeometry::to_page`] then
    /// takes the X and Y shares (Z = 1 − X − Y); `x` and `y` span 0 … 1 along the edges of
    /// the plot area.
    pub ternary: Option<TernaryMap>,
    /// Projection of a 3D layer. [`LayerGeometry::to_page`] then maps (x, y) on the floor of
    /// the box and [`LayerGeometry::to_data`] picks the point of the floor under the cursor;
    /// [`ThreeDMap::project`] maps full (x, y, z) points. `x` and `y` describe the X and Y
    /// ranges, laid along the edges of the plot area.
    pub three_d: Option<ThreeDMap>,
}

impl LayerGeometry {
    /// Page position of data point (`x`, `y`) in points (NaN parts if invalid for the scale).
    pub fn to_page(&self, x: f64, y: f64) -> Point {
        if let Some(m) = &self.three_d {
            return m.to_page(x, y, m.floor_z());
        }
        if let Some(t) = &self.ternary {
            return t.at(x, y, 1.0 - x - y);
        }
        match &self.polar {
            Some(p) => p.to_page(x, y),
            None => Point::new(self.x.to_pt(x), self.y.to_pt(y)),
        }
    }

    /// Data coordinates of page position `p` (inverse of [`LayerGeometry::to_page`]).
    pub fn to_data(&self, p: Point) -> (f64, f64) {
        if let Some(m) = &self.three_d {
            return m.to_floor(p);
        }
        if let Some(t) = &self.ternary {
            let (x, y, _) = t.to_data(p);
            return (x, y);
        }
        match &self.polar {
            Some(m) => m.to_data(p),
            None => (self.x.from_pt(p.x), self.y.from_pt(p.y)),
        }
    }
}

/// Result of [`build_scene`].
#[derive(Debug, Clone)]
pub struct BuiltScene {
    /// The drawing in points.
    pub scene: Scene,
    /// Model object of each id: `ObjectId(n)` was drawn for `ids[n]`.
    pub ids: Vec<ObjectPath>,
    /// Gradient rectangles and their layer origins, used by graph editing handles.
    pub color_bars: HashMap<ObjectId, (Rect, Point)>,
    /// One entry per layer of the graph, in order.
    pub layers: Vec<LayerGeometry>,
    /// Top-level scene primitives painted by each layer, in drawing order.
    pub layer_items: Vec<std::ops::Range<usize>>,
    /// Problems with the data of plots that are drawn as nothing (e.g. a heatmap of XYZ data
    /// that is not on a grid): the plot's path and a message, which is also written into the
    /// plot area.
    pub warnings: Vec<(ObjectPath, String)>,
    /// Rendered points of the requested plot, with their original data row indices.
    pub pick_points: Vec<(usize, Point)>,
}

impl BuiltScene {
    /// The model object an id was drawn for.
    pub fn path(&self, id: ObjectId) -> Option<&ObjectPath> {
        self.ids.get(usize::try_from(id.0).ok()?)
    }

    /// The model objects drawn completely inside `rect` (page points), in drawing order, each
    /// once: what a selection box picks. The page and layer backgrounds are larger than any
    /// box inside them and so never picked by accident.
    pub fn paths_in_rect(&self, rect: Rect) -> Vec<ObjectPath> {
        let mut out: Vec<ObjectPath> = Vec::new();
        for id in novaplot_render::objects_in_rect(&self.scene, rect) {
            if let Some(p) = self.path(id)
                && !out.contains(p)
            {
                out.push(p.clone());
            }
        }
        out
    }
}

/// Lays out and draws `graph` with data from `data`.
pub fn build_scene(graph: &Graph, data: &dyn DataSource, opts: &SceneOptions) -> BuiltScene {
    let page = Rect::new(0.0, 0.0, graph.page.width_pt(), graph.page.height_pt());
    let mut b = Builder {
        data,
        opts,
        page,
        ids: Vec::new(),
        index: HashMap::new(),
        color_bars: HashMap::new(),
        warnings: Vec::new(),
        pick_points: Vec::new(),
    };
    let mut items = Vec::new();

    if graph.page.background.visible {
        let id = b.id(&ObjectPath::parse("page"));
        push_fill(
            &mut items,
            page.to_path(0.1),
            graph.page.background.color,
            id,
        );
    }
    // Page annotations below the data lie under all layers; those bound to a layer are drawn
    // with it (above its grid, below its data).
    let below = |a: &Annotation| a.z_order == ZOrder::Below;
    annotations::draw_annotations(&mut b, &mut items, graph, &[], |a| {
        below(a) && a.home_layer().is_none()
    });
    let mut layers = Vec::with_capacity(graph.layers.len());
    let mut layer_items = Vec::with_capacity(graph.layers.len());
    for li in 0..graph.layers.len() {
        use crate::polar::Coordinates;
        let layer = &graph.layers[li];
        let start = items.len();
        let geometry = match layer.coordinates {
            Coordinates::Cartesian if three_d::is_3d(layer) => {
                three_d::draw_3d_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Cartesian if radar::is_radar(layer) => {
                radar::draw_radar_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Cartesian if parallel::is_parallel(layer) => {
                parallel::draw_parallel_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Cartesian if pie::pie_plot(layer).is_some() => {
                pie::draw_pie_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Cartesian if windrose::windrose_plot(layer).is_some() => {
                windrose::draw_windrose_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Cartesian => axes::draw_layer(&mut b, &mut items, graph, &layers, li),
            Coordinates::Polar => polar::draw_polar_layer(&mut b, &mut items, graph, &layers, li),
            Coordinates::Ternary => {
                ternary::draw_ternary_layer(&mut b, &mut items, graph, &layers, li)
            }
            Coordinates::Smith => smith::draw_smith_layer(&mut b, &mut items, graph, &layers, li),
        };
        layer_items.push(start..items.len());
        layers.push(geometry);
    }
    annotations::draw_annotations(&mut b, &mut items, graph, &layers, |a| !below(a));
    if graph.title.visible {
        let id = b.id(&ObjectPath::parse("title"));
        draw_text_label(&b, &mut items, &graph.title, id);
    }
    for (i, t) in graph.annotations.iter().enumerate() {
        if t.visible {
            let id = b.id(&ObjectPath::root().child(format!("text:{i}")));
            draw_text_label(&b, &mut items, t, id);
        }
    }

    let mut scene = Scene::new(page.width(), page.height());
    scene.items = items;
    b.pick_points.sort_unstable_by_key(|&(row, _)| row);
    b.pick_points.dedup_by_key(|&mut (row, _)| row);
    BuiltScene {
        scene,
        ids: b.ids,
        color_bars: b.color_bars,
        layers,
        layer_items,
        warnings: b.warnings,
        pick_points: b.pick_points,
    }
}

/// State shared by the drawing functions.
pub(crate) struct Builder<'a> {
    pub(crate) data: &'a dyn DataSource,
    pub(crate) opts: &'a SceneOptions,
    pub(crate) page: Rect,
    ids: Vec<ObjectPath>,
    index: HashMap<ObjectPath, ObjectId>,
    color_bars: HashMap<ObjectId, (Rect, Point)>,
    /// See [`BuiltScene::warnings`].
    pub(crate) warnings: Vec<(ObjectPath, String)>,
    pub(crate) pick_points: Vec<(usize, Point)>,
}

impl<'a> Builder<'a> {
    /// Source row indices and drawing ID for the foreground portion of this plot.
    pub(super) fn front_rows(
        &mut self,
        li: usize,
        pi: usize,
        path: &ObjectPath,
    ) -> Option<(&'a [usize], ObjectId)> {
        let (_, _, rows) = self
            .opts
            .front_rows
            .iter()
            .find(|(l, p, _)| (*l, *p) == (li, pi))?;
        Some((rows, self.id(&path.child("front_rows"))))
    }
    /// The id of a model object (allocated on first use).
    pub(crate) fn id(&mut self, path: &ObjectPath) -> ObjectId {
        if let Some(id) = self.index.get(path) {
            return *id;
        }
        let id = ObjectId(self.ids.len() as u64);
        self.ids.push(path.clone());
        self.index.insert(path.clone(), id);
        id
    }
}

/// Converts a model colour.
pub(crate) fn color(c: novaplot_core::Color) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// Stroke geometry of a line style; `None` if nothing would be drawn.
pub(crate) fn stroke_style(s: &LineStyle, cap: Cap) -> Option<Stroke> {
    if !s.visible || s.width <= 0.0 || s.color.a == 0 {
        return None;
    }
    let mut stroke = Stroke::new(s.width).with_caps(cap).with_join(Join::Round);
    let pattern = s.dash.pattern();
    if !pattern.is_empty() {
        let unit = s.width.max(1.0);
        stroke = stroke
            .with_caps(Cap::Butt)
            .with_dashes(0.0, pattern.iter().map(|d| d * unit));
    }
    Some(stroke)
}

/// Strokes `path` with a line style (nothing if the style is hidden or the path empty).
pub(crate) fn push_line(
    out: &mut Vec<Primitive>,
    path: BezPath,
    s: &LineStyle,
    cap: Cap,
    id: ObjectId,
) {
    if path.elements().len() < 2 {
        return;
    }
    if let Some(stroke) = stroke_style(s, cap) {
        out.push(
            StrokePath::new(path, stroke, color(s.color))
                .with_id(id)
                .into(),
        );
    }
}

/// Fills `path` (nothing if the colour is fully transparent or the path empty).
pub(crate) fn push_fill(
    out: &mut Vec<Primitive>,
    path: BezPath,
    c: novaplot_core::Color,
    id: ObjectId,
) {
    if c.a == 0 || path.elements().is_empty() {
        return;
    }
    out.push(FillPath::new(path, color(c)).with_id(id).into());
}

/// Polyline through `pts`.
pub(crate) fn polyline(pts: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            path.move_to(*p);
        } else {
            path.line_to(*p);
        }
    }
    path
}

/// Text style of a model font.
pub(crate) fn text_style(font: &Font) -> TextStyle {
    TextStyle {
        size: font.size.max(0.1),
        color: [font.color.r, font.color.g, font.color.b, font.color.a],
        bold: font.bold,
        italic: font.italic,
        markup: font.markup,
        align: HAlign::Center,
        ..TextStyle::default()
    }
}

/// Draws `text` (markup) with its `anchor` point at `pos`, rotated counter-clockwise by
/// `degrees`. Returns the axis-aligned bounds of the placed layout box.
pub(crate) fn draw_text(
    out: &mut Vec<Primitive>,
    pos: Point,
    anchor: Anchor,
    text: &str,
    font: &Font,
    degrees: f64,
    id: ObjectId,
) -> Rect {
    let layout = novaplot_text::layout(text, &text_style(font));
    let placement: Affine = layout.placement(pos, anchor, degrees);
    let corners = layout.placed_bounds(pos, anchor, degrees);
    for run in layout.runs {
        let c = novaplot_core::Color::rgba(run.color[0], run.color[1], run.color[2], run.color[3]);
        push_fill(out, placement * run.path, c, id);
    }
    corners[1..]
        .iter()
        .fold(Rect::from_points(corners[0], corners[0]), |r, p| {
            r.union_pt(*p)
        })
}

fn draw_text_label(b: &Builder, out: &mut Vec<Primitive>, t: &TextLabel, id: ObjectId) -> Rect {
    let pos = Point::new(
        b.page.x0 + b.page.width() * t.x / 100.0,
        b.page.y0 + b.page.height() * t.y / 100.0,
    );
    draw_text(out, pos, Anchor::Center, &t.text, &t.font, t.rotation, id)
}
