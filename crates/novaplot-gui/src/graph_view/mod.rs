//! Interactive graph canvas.
//!
//! The graph is laid out by the shared scene builder ([`novaplot_plot::scene::build_scene`]) and
//! rasterised by `novaplot-render`, the same pass SVG/PNG/PDF export use, so the screen and
//! exported files look identical. The raster is shown as a texture; selection and hover
//! highlights are painted on top as an egui overlay.
//!
//! Every primitive of the scene carries the [`ObjectPath`] of the part it was drawn for, so
//! clicking anything in the figure selects exactly that part in the inspector.

mod axis_drag;
mod color_bar;
pub(crate) mod drop_preview;
mod edit;
mod emphasis;
pub(crate) mod fit_overlay;
mod focus;
pub(crate) mod frame_drops;
mod handles;
mod overlap_picker;
mod point_select;
mod selection_draw;
pub(crate) use overlap_picker::plots_at_page;
#[cfg(test)]
mod object_names_tests;
pub(crate) mod preview;
mod raster;
mod select_box;
mod snap;
#[cfg(test)]
mod tests;
mod toolbar;

use self::axis_drag::{AxisTarget, axis_targets};
pub use self::axis_drag::{LimitEdit, plain_drag, set_plain_drag, tool_active};
use self::edit::*;
pub use self::fit_overlay::{CurveOverlay, layer_x_range, set_overlay};
pub use self::focus::{Focus, panel_order, step_panel};
pub use self::handles::pointer_coords;
use self::handles::*;
#[cfg(test)]
pub(crate) use self::point_select::data_point_on_screen;
pub use self::raster::with_cached_layers;
use self::raster::*;
pub use self::select_box::take_box_selection;
#[cfg(test)]
use self::selection_draw::highlight;
pub use self::snap::set_snap_parts;
use std::collections::HashMap;
use std::sync::Arc;

use egui::{
    Color32, ColorImage, Id, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Vec2,
};
use novaplot_core::Color;
use novaplot_core::props::{ObjectPath, Value};
use novaplot_plot::scene::{
    AxisMap, BuiltScene, LayerGeometry, SceneOptions, build_scene, resolve_point,
};
use novaplot_plot::{
    Annotation, AnnotationKind, Axes, AxisSide, Graph, Layer, ReferenceAxis, TextLabel,
};
use novaplot_render::kurbo::{self, BezPath, PathEl, Point};
use novaplot_render::{ObjectId, RgbaImage, Scene, bounds_of, hit_test, paths_of};

use novaplot_plot::Coords;
use novaplot_session::{Project, annotation_path};

use crate::annotate::{self, Placed, Tool};
use crate::cursor::{self, CursorMode, CursorState, Curve};
use crate::dnd::{self, DropAction, Payload};
use crate::text_edit::{Outcome, TextEditing};

/// Zoom and pan of the page view (view only, not part of the figure).
#[derive(Debug, Clone, PartialEq)]
pub struct ViewState {
    /// Transient copy of the active graph with the hovered formatting choice applied.
    pub preview: Option<Graph>,
    /// The control and delay that govern this view's preview.
    pub preview_hover: preview::PreviewHover,
    /// 1.0 = page fits the window.
    pub zoom: f32,
    /// Offset of the page centre in screen points.
    pub pan: Vec2,
    /// The object the open context menu belongs to.
    pub menu_target: ObjectPath,
    pub(crate) overlap: overlap_picker::Picker,
    /// The other selected objects of this graph (the primary one is passed to [`show`]): they
    /// get the selection highlight too. Set by the window before each frame.
    pub also_selected: Vec<ObjectPath>,
    /// Selected worksheet rows shown on this graph: (layer, plot, rows ascending) for every
    /// plot of the sheet they belong to. Set by the window.
    pub row_marks: Vec<(usize, usize, Vec<usize>)>,
    /// Plots (layer, plot) of this graph that show the same data as a selected plot,
    /// possibly of another graph (SI-02): they get a thin outline in the related colour. Set
    /// by the window.
    pub related_plots: Vec<(usize, usize)>,
    /// The plot (layer, plot) under the pointer in the last frame, by its curve, symbols or
    /// legend entry: the source of the linked hover (SI-01). Set by [`show`].
    pub hovered_plot: Option<(usize, usize)>,
    /// The layer focused in this view (SI-04): the view is fitted to it and the rest of the
    /// page is veiled.
    pub focus: Option<Focus>,
    /// Emphasis of the selection (SI-03) as switched by "Emphasise selection" for the current
    /// selection; `None` follows [`Self::emphasis_default`]. The window resets it to `None`
    /// when nothing is selected any more.
    pub emphasis: Option<bool>,
    /// The preference "Emphasise the selection": emphasis is on whenever something is
    /// selected, unless switched off. Set by the window.
    pub emphasis_default: bool,
    /// Opacity of both focus and emphasis veils.
    pub dim_opacity: f32,
    /// Plot on which the user directly picked points.
    pub picked_plot: Option<(usize, usize)>,
    /// Data reader and cursors.
    pub cursor: CursorState,
    /// The active drawing tool.
    pub tool: Tool,
    /// The first point of the annotation being drawn.
    pub drawing: Option<Placed>,
    /// The data point (layer, plot, worksheet row) the open context menu belongs to: the one
    /// the data reader snapped to, or the nearest point of a right-clicked plot.
    pub menu_point: Option<(usize, usize, usize)>,
    /// Number of annotation and layer drags and zoom-tool steps so far (each is its own undo
    /// step).
    pub shape_drags: u64,
    /// Zoom tool: the layer and page point where the zoom box being dragged starts.
    pub zoom_from: Option<(usize, Point)>,
    /// Read-only canvas (presentation view): clicks and drags do not select or edit and there
    /// is no context menu; the zoom tool, data reader and cursors still work.
    pub read_only: bool,
    /// Accept plot and column drags in a view-only canvas frame.
    pub accepts_drops: bool,
    /// Graph name and [`structure`] last shown: when they change, the half-drawn annotation,
    /// zoom box and reader menu point (which hold layer and plot indices) are dropped.
    pub seen: Option<(String, Vec<usize>)>,
    /// The wheel (two-finger scroll) zooms the axes of the layer under the pointer, and the
    /// wheel with Ctrl/⌘ zooms the page view. Off (default): the wheel scrolls the page view,
    /// and with Ctrl/⌘ it zooms the axes. Pinching always zooms the page view. Follows
    /// [`set_wheel_zooms_data`] once that was called.
    pub wheel_zooms_data: bool,
    /// The last press was on this canvas, so the arrow keys move the selected part.
    pub keys_here: bool,
    /// A legend entry being renamed in place.
    pub renaming: Option<Rename>,
    /// A title, axis title or annotation text being edited in place.
    pub editing: Option<TextEditing>,
    /// An axis limit being typed over its first or last tick label.
    pub limit: Option<LimitEdit>,
}

/// A plot renamed in place over its legend entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Rename {
    /// Layer index of the plot.
    pub layer: usize,
    /// Plot index in the layer.
    pub plot: usize,
    /// The text being edited.
    pub text: String,
    /// The name shown when renaming started (unchanged text is not written, so an automatic
    /// name keeps following its column).
    pub original: String,
    /// Where the entry's text is drawn, in page points.
    pub at: kurbo::Rect,
    /// The text field still has to take the keyboard focus.
    pub focus: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            preview: None,
            preview_hover: Default::default(),
            zoom: 1.0,
            pan: Vec2::ZERO,
            menu_target: ObjectPath::root(),
            overlap: Default::default(),
            also_selected: Vec::new(),
            row_marks: Vec::new(),
            related_plots: Vec::new(),
            hovered_plot: None,
            focus: None,
            emphasis: None,
            emphasis_default: false,
            dim_opacity: emphasis::VEIL_OPACITY,
            picked_plot: None,
            cursor: CursorState::default(),
            tool: Tool::Select,
            drawing: None,
            menu_point: None,
            shape_drags: 0,
            zoom_from: None,
            read_only: false,
            accepts_drops: false,
            seen: None,
            wheel_zooms_data: false,
            keys_here: false,
            renaming: None,
            editing: None,
            limit: None,
        }
    }
}

fn wheel_pref_id() -> Id {
    Id::new("graph_wheel_zooms_data")
}

/// Whether the wheel zooms the axes in every graph view (see [`ViewState::wheel_zooms_data`]).
pub fn wheel_zooms_data(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(wheel_pref_id()))
        .unwrap_or(false)
}

/// Sets [`ViewState::wheel_zooms_data`] for every graph view (the "Wheel zooms data" command
/// and the preferences).
pub fn set_wheel_zooms_data(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(wheel_pref_id(), on));
}

impl ViewState {
    /// Switches to drawing tool `tool` (the data reader and cursors are left: a click either
    /// draws or reads).
    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.drawing = None;
        self.zoom_from = None;
        if tool.draws() {
            self.cursor.leave();
        }
    }

    /// Whether the selection is emphasised (SI-03): switched on, or on by the preference and
    /// not switched off.
    pub fn emphasised(&self) -> bool {
        self.emphasis.unwrap_or(self.emphasis_default)
    }
}

/// Something the user did on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewEvent {
    /// Select an object.
    Select(ObjectPath),
    /// Double-click on a part: select it and open its format popup at this screen position.
    Format(ObjectPath, Pos2),
    /// Change a property (from dragging, panning or zooming).
    Set {
        /// Object.
        path: ObjectPath,
        /// Property key.
        key: &'static str,
        /// New value.
        value: Value,
        /// Undo merge key (one undo step per gesture).
        merge: String,
        /// Undo label.
        label: &'static str,
    },
    /// Something was dropped onto the canvas (columns, a workbook or a plot).
    Drop(DropAction),
    /// Add a reference line to a layer (from the cursor read-out).
    AddReference {
        /// Layer index.
        layer: usize,
        /// Axis the value belongs to.
        axis: ReferenceAxis,
        /// Position in data units.
        value: f64,
    },
    /// Add an annotation (drawn with a tool or from the cursor read-out) and select it.
    AddAnnotation(Annotation),
    /// Replace annotation `index` (moved or reshaped by dragging).
    SetAnnotation {
        /// Index in `Graph::shapes`.
        index: usize,
        /// The changed annotation.
        annotation: Annotation,
        /// Undo merge key (one undo step per drag).
        merge: String,
    },
    /// Label a worksheet row of a plot with a callout (data reader context menu).
    AnnotatePoint {
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
        /// Worksheet row (0-based).
        row: usize,
    },
    /// Open the worksheet of a plot with this row selected (a pinned data-reader point or a
    /// right-clicked point, e.g. a peak marker).
    GoToRow {
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
        /// Worksheet row (0-based).
        row: usize,
    },
    /// Select the worksheet rows of points picked on the graph: (layer, plot, rows ascending)
    /// of the plot they were picked on; `None` clears the row selection.
    SelectPoints(Option<(usize, usize, Vec<usize>)>),
    /// Run a command (from the menu on selected points).
    Command(crate::commands::Cmd),
    /// An interaction with the fit workbench's overlay.
    Fit(crate::fit_view::FitEvent),
}

/// Height of the band below a layer that counts as its bottom axis for drops, in points.
const AXIS_BAND: f64 = 40.0;

/// Pick distance in screen points.
const HIT_TOLERANCE: f32 = 5.0;

/// Largest texture side in pixels; larger views are rasterised at a lower resolution.
const MAX_TEXTURE: f64 = 4096.0;

/// Most points of selected rows marked per plot.
const MAX_ROW_MARKS: usize = 2000;

/// Most points drawn for one highlighted plot.
const MAX_HIGHLIGHT_POINTS: usize = 20_000;

/// Converts a model colour.
pub fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub use novaplot_session::object_names::{ObjectNames, part_role as part_name};

/// Compact part name where the tree already identifies the owner.
pub(crate) fn short_part_name(segment: &str, obj: &dyn novaplot_core::props::Inspect) -> String {
    match (segment, obj.type_schema().name) {
        ("title", "Axis title") => "Title".into(),
        ("line", _) => "Line".into(),
        ("background", _) => "Background".into(),
        _ => part_name(segment, obj),
    }
}

/// Tree label, preserving contextual axis names and the names of individual plots and layers.
pub(crate) fn tree_name(
    names: &ObjectNames<'_>,
    path: &ObjectPath,
    obj: &dyn novaplot_core::props::Inspect,
) -> String {
    match path.0.last() {
        Some(seg)
            if !seg.contains(':')
                && !matches!(
                    obj.type_schema().name,
                    "Axis" | "Angle axis" | "Radial axis"
                ) =>
        {
            short_part_name(seg, obj)
        }
        _ => names.label(path),
    }
}

/// Number of layers, texts and shapes, and of plots and reference lines in each layer. Paths
/// and indices held across frames (an open popup, a drag in progress) are only valid while
/// this stays the same: after a delete, undo or redo they may name another part.
pub(crate) fn structure(graph: &Graph) -> Vec<usize> {
    let mut s = vec![
        graph.layers.len(),
        graph.annotations.len(),
        graph.shapes.len(),
    ];
    for l in &graph.layers {
        s.extend([l.plots.len(), l.references.len()]);
    }
    s
}

/// A drag in progress, with the graph name and [`structure`] it started on: when either
/// changes during the drag (undo, a script, another graph shown) it is cancelled instead of
/// moving another part.
type HeldDrag = Option<((String, Vec<usize>), Drag)>;

#[derive(Debug, Clone)]
enum Drag {
    ColorBar(color_bar::BarDrag),
    /// Moving an annotation or the title (`x`, `y` in % of the page).
    Text {
        path: ObjectPath,
        x0: f64,
        y0: f64,
    },
    /// Moving a legend (offsets in pt).
    Legend {
        path: ObjectPath,
        x0: f64,
        y0: f64,
    },
    /// Panning the data of a layer and the layers on its area (maps in page points).
    Pan {
        layer: usize,
        axes: Vec<AxisTarget>,
    },
    /// Moving an annotation (`end: None`) or one of its points (`Some(true)`: the end point),
    /// starting from `original`; `from` is the grabbed point's page position.
    Shape {
        index: usize,
        end: Option<bool>,
        original: Annotation,
        from: Point,
    },
    /// Moving (`grip: None`) or resizing a layer by a corner or edge handle, starting from its
    /// `left`, `top`, `width`, `height` in % of the page.
    Layer {
        layer: usize,
        rect: [f64; 4],
        grip: Option<Grip>,
        /// A grid panel's Shift-drag previews its destination until release.
        panel_origin: Option<Pos2>,
    },
    /// Resizing the page by a handle from its `size` (mm); `k` is the zoom (screen points per
    /// page point) at the start, as the view refits the page while it changes.
    Page {
        size: (f64, f64),
        grip: Grip,
        k: f32,
    },
    /// Scaling a text's font (path of the font, size at the start) by a corner handle; the
    /// text's centre and the grabbed point in page points.
    TextSize {
        font: ObjectPath,
        size: f64,
        center: Point,
        from: Point,
    },
    /// Rotating a page text or the title about its centre by its rotation handle.
    TextRotate {
        path: ObjectPath,
        center: Point,
        from: Point,
    },
    /// Panning or stretching one axis by its line, ticks or labels.
    Axis(axis_drag::AxisDrag),
}

/// Smallest layer side in % of the page when resizing.
const MIN_LAYER_SIZE: f64 = novaplot_session::MIN_LAYER_SIZE;

/// Status bar hint for the gesture under the pointer, written by [`show`] each frame.
fn gesture_hint_id() -> Id {
    Id::new("graph_gesture_hint")
}

/// What dragging at the pointer would do in the graph view (e.g. "Shift+drag: move layer"),
/// for the status bar; `None` when there is nothing special to say.
pub fn gesture_hint(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<Option<String>>(gesture_hint_id()))
        .flatten()
}

/// The laid-out graph plus lookups for interaction. Coordinates are page points.
struct Built {
    scene: BuiltScene,
    /// Id of every drawn part.
    index: HashMap<ObjectPath, ObjectId>,
    /// Text-like parts that are picked by their bounding box (not their glyph outlines), in
    /// pick order: annotations, title, legend, axis titles, tick labels.
    boxes: Vec<(ObjectPath, kurbo::Rect)>,
    /// Layout options shared by the page and the foreground row pass.
    options: SceneOptions,
    /// Device pixels per point the scene was laid out for.
    px_per_pt: f64,
    /// Highlight lines of the plots hovered or selected so far (page points, see
    /// [`highlight_lines`]), so hovering a huge plot does not flatten its paths every frame.
    lines: std::sync::Mutex<HashMap<ObjectId, Arc<Vec<Vec<Point>>>>>,
}

impl Built {
    /// Lays out `graph` for display at `px_per_pt` device pixels per point.
    fn new(graph: &Graph, project: &Project, px_per_pt: f64) -> Self {
        Self::with_picks(graph, project, px_per_pt, None, Vec::new())
    }

    fn with_picks(
        graph: &Graph,
        project: &Project,
        px_per_pt: f64,
        pick_plot: Option<(usize, usize)>,
        dimmed_pick_points: Vec<usize>,
    ) -> Self {
        #[cfg(test)]
        tests::COUNTS.with(|c| c.set((c.get().0 + 1, c.get().1)));
        let opts = SceneOptions {
            legend_lists_hidden: true,
            pick_plot,
            dimmed_pick_points,
            ..SceneOptions::for_pixels_per_pt(px_per_pt)
        };
        let scene = build_scene(graph, project, &opts);
        let index: HashMap<ObjectPath, ObjectId> = scene
            .ids
            .iter()
            .enumerate()
            .map(|(i, p)| (p.clone(), ObjectId(i as u64)))
            .collect();
        let mut boxes: Vec<(u8, ObjectPath, kurbo::Rect)> = scene
            .ids
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let rank = box_rank(p)?;
                let r = bounds_of(&scene.scene, ObjectId(i as u64))?;
                Some((rank, p.clone(), r))
            })
            .collect();
        boxes.sort_by_key(|b| b.0);
        Self {
            scene,
            options: opts,
            index,
            boxes: boxes.into_iter().map(|(_, p, r)| (p, r)).collect(),
            px_per_pt,
            lines: std::sync::Mutex::default(),
        }
    }

    /// The highlight lines of part `id` (page points), made once per scene.
    fn lines_of(&self, id: ObjectId) -> Arc<Vec<Vec<Point>>> {
        let mut cache = self
            .lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .entry(id)
            .or_insert_with(|| {
                let px = 1.0 / self.px_per_pt.max(1e-6);
                Arc::new(highlight_lines(
                    &paths_of(&self.scene.scene, id),
                    0.5 * px,
                    px,
                ))
            })
            .clone()
    }

    fn page(&self) -> kurbo::Rect {
        kurbo::Rect::new(
            0.0,
            0.0,
            self.scene.scene.width_pt,
            self.scene.scene.height_pt,
        )
    }

    /// The part under `p` (page points), picked within `tol` points.
    fn pick(&self, p: Point, tol: f64) -> Option<ObjectPath> {
        self.pick_using(p, tol, || {
            hit_test(&self.scene.scene, p, tol).and_then(|id| self.scene.path(id))
        })
    }

    fn pick_using<'a>(
        &'a self,
        p: Point,
        tol: f64,
        geometry: impl FnOnce() -> Option<&'a ObjectPath>,
    ) -> Option<ObjectPath> {
        let slack = tol * 0.4;
        if let Some((path, _)) = self
            .boxes
            .iter()
            .find(|(_, r)| r.inflate(slack, slack).contains(p))
        {
            return Some(path.clone());
        }
        if let Some(path) = geometry()
            && path.0 != ["page"]
        {
            return Some(path.clone());
        }
        // Layers and the page are pickable even when their background is not drawn.
        if let Some(li) = self.scene.layers.iter().rposition(|g| g.rect.contains(p)) {
            return Some(layer_path(li));
        }
        self.page().contains(p).then(|| ObjectPath::parse("page"))
    }

    /// Bounding box of a part in page points; for a part drawn only through its sub-parts
    /// (an axis), the box around them.
    fn rect_with_parts(&self, path: &ObjectPath) -> Option<kurbo::Rect> {
        if let Some(r) = self.rect_of(path) {
            return Some(r);
        }
        self.index
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .filter_map(|(_, id)| bounds_of(&self.scene.scene, *id))
            .reduce(|a, b| a.union(b))
    }

    /// Bounding box of a part in page points.
    fn rect_of(&self, path: &ObjectPath) -> Option<kurbo::Rect> {
        if let Some(r) = self
            .index
            .get(path)
            .and_then(|id| bounds_of(&self.scene.scene, *id))
        {
            return Some(r);
        }
        match path.0.as_slice() {
            [page] if page == "page" => Some(self.page()),
            [layer] => {
                let li: usize = layer.strip_prefix("layer:")?.parse().ok()?;
                self.scene.layers.get(li).map(|g| g.rect)
            }
            _ => None,
        }
    }

    /// The entry rows of the legend of layer `li` (the scene draws the legend as one part, so
    /// rows are derived from its bounds; they are evenly spaced).
    fn legend_rows(&self, graph: &Graph, li: usize) -> Option<LegendRows> {
        let layer = graph.layers.get(li)?;
        if !layer.legend.visible {
            return None;
        }
        // The view lists hidden plots too (greyed).
        let entries = graph.legend_entries_with(li, true);
        let rect = self.rect_of(&layer_path(li).child("legend"))?;
        let pad = layer.legend.padding;
        let row_h = (rect.height() - 2.0 * pad) / entries.len().max(1) as f64;
        (!entries.is_empty() && row_h > 0.0).then_some(LegendRows {
            rect,
            pad,
            row_h,
            sample: layer.legend.sample_length,
            entries,
        })
    }
}

/// Geometry of the entries of a drawn legend.
struct LegendRows {
    rect: kurbo::Rect,
    pad: f64,
    row_h: f64,
    /// Length of the line sample at the start of each row.
    sample: f64,
    /// (layer, plot) of each row (a double-Y legend lists the plots of several layers).
    entries: Vec<(usize, usize)>,
}

impl LegendRows {
    /// Whether `x` lies on the samples (left of the entry texts).
    fn on_sample(&self, x: f64) -> bool {
        x < self.rect.x0 + self.pad + self.sample + 2.0
    }

    /// The text part of the row at height `y`, as far as the box reaches (at least 80 pt).
    fn text_rect(&self, y: f64) -> kurbo::Rect {
        let row = ((y - self.rect.y0 - self.pad) / self.row_h)
            .floor()
            .max(0.0);
        let y0 = self.rect.y0 + self.pad + self.row_h * row;
        let x0 = self.rect.x0 + self.pad + self.sample + 2.0;
        kurbo::Rect::new(x0, y0, self.rect.x1.max(x0 + 80.0), y0 + self.row_h)
    }

    /// The whole row `k` (sample and text), in page points.
    fn row_rect(&self, k: usize) -> kurbo::Rect {
        let y0 = self.rect.y0 + self.pad + self.row_h * k as f64;
        kurbo::Rect::new(self.rect.x0, y0, self.rect.x1, y0 + self.row_h)
    }

    /// (layer, plot) of the row at height `y`.
    fn plot_at(&self, y: f64) -> Option<(usize, usize)> {
        let row = ((y - self.rect.y0 - self.pad) / self.row_h).floor();
        (row >= 0.0)
            .then(|| self.entries.get(row as usize).copied())
            .flatten()
    }

    /// Row boundary nearest to `y` (`0..=rows`) and its height.
    fn gap_at(&self, y: f64) -> (usize, f64) {
        let n = self.entries.len();
        let row = ((y - self.rect.y0 - self.pad) / self.row_h)
            .round()
            .clamp(0.0, n as f64) as usize;
        (row, self.rect.y0 + self.pad + self.row_h * row as f64)
    }
}

/// The layer a drop at `p` goes to: the topmost layer there; on a double-Y area the layer of
/// the right Y axis in the right quarter, else the layer of the left axis.
fn drop_layer(layers: &[LayerGeometry], p: Point) -> Option<usize> {
    let li = layers.iter().rposition(|g| g.rect.contains(p))?;
    let rect = layers[li].rect;
    let group: Vec<usize> = (0..layers.len())
        .filter(|&j| layers[j].rect == rect)
        .collect();
    if group.len() < 2 {
        return Some(li);
    }
    let right = p.x > rect.x1 - rect.width() * 0.25;
    Some(if right {
        group
            .iter()
            .rev()
            .copied()
            .find(|&j| layers[j].y_axis.1 == AxisSide::Right)
            .unwrap_or(li)
    } else {
        group[0]
    })
}

/// "in layer N" or "on the right Y axis (layer N)" for drop hints.
fn layer_name(layers: &[LayerGeometry], li: usize) -> String {
    let shared = layers.iter().filter(|g| g.rect == layers[li].rect).count() > 1;
    if shared && layers[li].y_axis.1 == AxisSide::Right {
        format!("on the right Y axis (layer {})", li + 1)
    } else if shared {
        format!("on the left Y axis (layer {})", li + 1)
    } else {
        format!("in layer {}", li + 1)
    }
}

/// How a drop target is shown while a payload hovers over it (page points).
#[derive(Debug, Clone, Copy, PartialEq)]
enum DropHint {
    /// Highlight an area.
    Area(kurbo::Rect),
    /// Show an insertion line.
    Line(Point, Point),
}

/// Keys and context of a drop besides the pointer position.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct DropInput {
    /// Alt/Option is held: plots are copied.
    copy: bool,
    /// Shift is held: a column replaces the selected plot's Y, or onto a curve becomes its X
    /// error.
    shift: bool,
    /// The selected plot of this graph (layer, plot), if any.
    selected: Option<(usize, usize)>,
    /// Pick tolerance for curves in page points (0: curves are no targets).
    tol: f64,
}

/// The bands along the four edges of a layer's plot area where the axes are (page points):
/// left, right, top, bottom.
fn axis_bands(g: &LayerGeometry) -> [kurbo::Rect; 4] {
    let r = g.rect;
    [
        kurbo::Rect::new(r.x0 - AXIS_BAND, r.y0, r.x0, r.y1),
        kurbo::Rect::new(r.x1, r.y0, r.x1 + AXIS_BAND, r.y1),
        kurbo::Rect::new(r.x0, r.y0 - AXIS_BAND, r.x1, r.y0),
        kurbo::Rect::new(r.x0, r.y1, r.x1, r.y1 + AXIS_BAND),
    ]
}

/// The layer on the area of layer `li` whose `side` axis is its own (a right-Y or top-X
/// partner), if any: the last one drawn.
fn partner(layers: &[LayerGeometry], li: usize, x: bool, side: AxisSide) -> Option<usize> {
    let rect = layers[li].rect;
    (0..layers.len()).rev().find(|&j| {
        layers[j].rect == rect
            && if x {
                layers[j].x_axis == (j, side)
            } else {
                layers[j].y_axis == (j, side)
            }
    })
}

/// What dropping columns `cols` of workbook `book` at `p` (page points) onto graph `index`
/// does (SI-08): onto a legend, plot them with their entries at the insertion line; onto a
/// curve, use the first as its Y error (Shift: X error); onto the plot area, plot them (Shift
/// with a plot selected: replace its Y); onto the axis bands: bottom sets X, left plots on the
/// left Y, right plots on the right Y (a new right-Y layer if there is none), top sets X of a
/// top-axis partner layer (no target without one). Places that are not clear are no target.
fn column_drop_target(
    built: &Built,
    graph: &Graph,
    index: usize,
    p: Point,
    (book, cols): (usize, &[usize]),
    (input, project): (DropInput, &Project),
) -> Option<(DropAction, DropHint, String)> {
    let layers = &built.scene.layers;
    let &col = cols.first()?;
    let column = |c: usize| {
        project
            .workbooks
            .get(book)
            .and_then(|w| w.columns.get(c))
            .map_or_else(
                || format!("column {}", c + 1),
                |c| c.meta.short_name.clone(),
            )
    };
    let names = cols
        .iter()
        .map(|&c| column(c))
        .collect::<Vec<_>>()
        .join(", ");
    // The legend: the new plots' entries at the insertion line.
    for li in (0..layers.len()).rev() {
        let Some(rows) = built.legend_rows(graph, li) else {
            continue;
        };
        if !rows.rect.contains(p) {
            continue;
        }
        let (row, y) = rows.gap_at(p.y);
        // A double-Y legend lists several layers: the entry below the line (or above it at
        // the end) says which layer.
        let (layer, at) = match rows.entries.get(row) {
            Some(&(l, pi)) => (l, pi),
            None => rows.entries.last().map_or((li, 0), |&(l, pi)| (l, pi + 1)),
        };
        let action = DropAction::InsertColumns {
            graph: index,
            layer,
            book,
            cols: cols.to_vec(),
            at,
        };
        let line = DropHint::Line(Point::new(rows.rect.x0, y), Point::new(rows.rect.x1, y));
        return Some((
            action,
            line,
            format!("plot {names} at legend position {}", row + 1),
        ));
    }
    let layer_at = drop_layer(layers, p);
    // A curve: within the pick tolerance only, else the plot area takes the drop.
    if input.tol > 0.0
        && layer_at.is_some()
        && let Some((layer, plot)) = built.pick(p, input.tol).as_ref().and_then(plot_at)
        && let Some(target) = graph.layers.get(layer).and_then(|l| l.plots.get(plot))
    {
        let axis = if input.shift {
            dnd::ErrorAxis::X
        } else {
            dnd::ErrorAxis::Y
        };
        let what = if input.shift { "X error" } else { "Y error" };
        let action = DropAction::SetError {
            graph: index,
            layer,
            plot,
            book,
            col,
            axis,
        };
        let curve = layer_path(layer).child(format!("plot:{plot}"));
        let hint = DropHint::Area(built.rect_of(&curve).unwrap_or(layers[layer].rect));
        let name = target.display_name(project);
        return Some((
            action,
            hint,
            format!("use {} as {what} of {name}", column(col)),
        ));
    }
    if let Some(li) = layer_at {
        let area = DropHint::Area(layers[li].rect);
        if input.shift {
            // Replace the Y of the selected plot; without one, no target (not a guess).
            let (layer, plot) = input.selected?;
            let target = graph.layers.get(layer)?.plots.get(plot)?;
            let action = DropAction::ReplaceY {
                graph: index,
                layer,
                plot,
                book,
                col,
            };
            let name = target.display_name(project);
            return Some((
                action,
                area,
                format!("use {} as Y of {name} instead", column(col)),
            ));
        }
        let action = DropAction::AddColumns {
            graph: index,
            layer: li,
            book,
            cols: cols.to_vec(),
        };
        return Some((action, area, format!("plot {}", layer_name(layers, li))));
    }
    // The axis bands. The bottom one first (as before): it sets X.
    for li in (0..layers.len()).rev() {
        let [left, right, top, bottom] = axis_bands(&layers[li]);
        if bottom.contains(p) {
            let action = DropAction::SetX {
                graph: index,
                layer: li,
                book,
                col,
            };
            let hint = format!("use {} as X of layer {}", column(col), li + 1);
            return Some((action, DropHint::Area(bottom), hint));
        }
        if left.contains(p) {
            let layer = (0..layers.len())
                .find(|&j| layers[j].rect == layers[li].rect)
                .unwrap_or(li);
            let action = DropAction::AddColumns {
                graph: index,
                layer,
                book,
                cols: cols.to_vec(),
            };
            let hint = format!("plot {names} on the left Y axis (layer {})", layer + 1);
            return Some((action, DropHint::Area(left), hint));
        }
        if right.contains(p) {
            return Some(match partner(layers, li, false, AxisSide::Right) {
                Some(layer) => (
                    DropAction::AddColumns {
                        graph: index,
                        layer,
                        book,
                        cols: cols.to_vec(),
                    },
                    DropHint::Area(right),
                    format!("plot {names} on the right Y axis (layer {})", layer + 1),
                ),
                None => (
                    DropAction::AddRightY {
                        graph: index,
                        host: li,
                        book,
                        cols: cols.to_vec(),
                    },
                    DropHint::Area(right),
                    format!("plot {names} on a new right Y axis"),
                ),
            });
        }
        if top.contains(p) {
            let layer = partner(layers, li, true, AxisSide::Top)?;
            let action = DropAction::SetX {
                graph: index,
                layer,
                book,
                col,
            };
            let hint = format!(
                "use {} as X of the top axis (layer {})",
                column(col),
                layer + 1
            );
            return Some((action, DropHint::Area(top), hint));
        }
    }
    // Elsewhere on the page: the first layer.
    (built.page().contains(p) && !graph.layers.is_empty()).then(|| {
        let action = DropAction::AddColumns {
            graph: index,
            layer: 0,
            book,
            cols: cols.to_vec(),
        };
        (
            action,
            DropHint::Area(built.page()),
            format!("plot {}", layer_name(layers, 0)),
        )
    })
}

/// What dropping `payload` at `p` (page points) onto graph `index` would do, and how to show
/// it ([`DropInput`]: keys and selection; `project` names columns and plots in the hint).
fn drop_target(
    built: &Built,
    (graph, index, project): (&Graph, usize, &Project),
    p: Point,
    payload: &Payload,
    input: DropInput,
) -> Option<(DropAction, DropHint, String)> {
    let copy = input.copy;
    let layers = &built.scene.layers;
    let layer_at = drop_layer(layers, p);
    let page = built.page();
    let area = |li: usize| DropHint::Area(layers[li].rect);
    match payload {
        Payload::Columns { book, cols } => {
            column_drop_target(built, graph, index, p, (*book, cols), (input, project))
        }
        Payload::Workbook(book) | Payload::Sheet(book) => {
            let (layer, hint) = match layer_at {
                Some(li) => (li, area(li)),
                None if page.contains(p) && !graph.layers.is_empty() => (0, DropHint::Area(page)),
                None => return None,
            };
            let action = DropAction::PlotBook {
                graph: index,
                layer,
                book: *book,
            };
            Some((
                action,
                hint,
                format!("plot all Y columns {}", layer_name(layers, layer)),
            ))
        }
        Payload::Plot {
            graph: g,
            layer: l,
            plot,
        } => {
            let mv = |to_layer, to_index| DropAction::MovePlot {
                graph: *g,
                layer: *l,
                plot: *plot,
                to_graph: index,
                to_layer,
                to_index,
                copy,
            };
            let verb = if copy { "copy" } else { "move" };
            for li in (0..layers.len()).rev() {
                let Some(rows) = built.legend_rows(graph, li) else {
                    continue;
                };
                if !rows.rect.contains(p) {
                    continue;
                }
                let (row, y) = rows.gap_at(p.y);
                let before = rows
                    .entries
                    .get(row)
                    .filter(|e| e.0 == li)
                    .map_or(graph.layers[li].plots.len(), |e| e.1);
                let same = *g == index && *l == li;
                let to = if same && !copy {
                    dnd::final_index(*plot, before)
                } else {
                    before
                };
                if same && !copy && to == *plot {
                    return None;
                }
                let line = DropHint::Line(Point::new(rows.rect.x0, y), Point::new(rows.rect.x1, y));
                return Some((
                    mv(li, Some(to)),
                    line,
                    format!("{verb} to legend position {}", row + 1),
                ));
            }
            let li = layer_at?;
            if *g == index && *l == li && !copy {
                return None;
            }
            Some((
                mv(li, None),
                area(li),
                format!("{verb} {}", layer_name(layers, li)),
            ))
        }
        Payload::Note(_)
        | Payload::Graph(_)
        | Payload::Folder(_)
        | Payload::Cells { .. }
        | Payload::Layer { .. } => None,
    }
}

/// Where data point (`x`, `y`) of layer `layer` of `graph` is drawn, as fractions of the page
/// (0 … 1 from the top left corner), for GUI tests that aim at a curve.
#[cfg(test)]
pub(crate) fn page_fraction(
    graph: &Graph,
    project: &Project,
    layer: usize,
    (x, y): (f64, f64),
) -> (f32, f32) {
    let built = Built::new(graph, project, 1.0);
    let p = built.scene.layers[layer].to_page(x, y);
    let page = built.page();
    ((p.x / page.width()) as f32, (p.y / page.height()) as f32)
}

/// The legend box of layer `layer` of `graph` (`None`: the plot area of layer 0) as drawn,
/// as fractions of the page (left, top, right, bottom), for GUI tests that drop there.
#[cfg(test)]
pub(crate) fn box_fraction(
    graph: &Graph,
    project: &Project,
    layer: Option<usize>,
) -> Option<(f32, f32, f32, f32)> {
    let built = Built::new(graph, project, 1.0);
    let r = match layer {
        Some(li) => built.legend_rows(graph, li)?.rect,
        None => built.scene.layers.first()?.rect,
    };
    let page = built.page();
    let (w, h) = (page.width(), page.height());
    Some((
        (r.x0 / w) as f32,
        (r.y0 / h) as f32,
        (r.x1 / w) as f32,
        (r.y1 / h) as f32,
    ))
}

/// (layer, plot) of a path inside a plot (`layer:0/plot:2`, `layer:0/plot:2/symbol`).
pub(crate) fn plot_at(path: &ObjectPath) -> Option<(usize, usize)> {
    let segs = &path.0;
    let li = segs.first()?.strip_prefix("layer:")?.parse().ok()?;
    let pi = segs.get(1)?.strip_prefix("plot:")?.parse().ok()?;
    Some((li, pi))
}

/// The plot a primary drag starting at `p` picks up: the selected plot, grabbed by its curve
/// or its legend entry. Other drags pan the layer or move the legend as before.
fn plot_drag_source(
    built: &Built,
    graph: &Graph,
    selection: Option<&ObjectPath>,
    picked: Option<&ObjectPath>,
    p: Point,
) -> Option<(usize, usize)> {
    let selected = selection.filter(|s| s.0.len() == 2).and_then(plot_at)?;
    picked_plot(built, graph, picked?, p).filter(|plot| *plot == selected)
}

/// The curve or legend row grabbed at the pointer's press origin.
fn picked_plot(
    built: &Built,
    graph: &Graph,
    path: &ObjectPath,
    p: Point,
) -> Option<(usize, usize)> {
    let [host, seg] = path.0.as_slice() else {
        return None;
    };
    if seg == "legend" {
        let host = host.strip_prefix("layer:")?.parse().ok()?;
        built.legend_rows(graph, host)?.plot_at(p.y)
    } else {
        plot_at(path)
    }
}

fn layer_path(li: usize) -> ObjectPath {
    ObjectPath::root().child(format!("layer:{li}"))
}

fn box_rank(path: &ObjectPath) -> Option<u8> {
    let last = path.0.last()?.as_str();
    let in_axis = path.0.iter().any(|s| s == "axes");
    let in_shape = path.0.first().is_some_and(|s| s.starts_with("shape:"));
    match last {
        s if s.starts_with("text:") => Some(0),
        "text" if in_shape => Some(0),
        "title" if !in_axis => Some(1),
        "legend" | "color_bar" => Some(2),
        "title" => Some(3),
        "labels" => Some(4),
        _ => None,
    }
}

fn is_plot(path: &ObjectPath) -> bool {
    path.0.last().is_some_and(|s| s.starts_with("plot:"))
}

/// Paints the graph and handles interaction. Returns what the user did.
///
/// `revision` must change whenever the graph or its data change (the session's
/// [`revision`](novaplot_session::Session::revision)); the scene is rebuilt only then or when
/// the zoom changes. `index` is the graph's index in the project (for drag and drop).
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    graph: &Graph,
    index: usize,
    project: &Project,
    revision: u64,
    state: &mut ViewState,
    selection: Option<&ObjectPath>,
    menu: &mut dyn FnMut(&mut egui::Ui, &ObjectPath),
) -> Vec<ViewEvent> {
    show_with_fit(
        ui, graph, index, project, revision, state, selection, false, None, menu,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_with_fit(
    ui: &mut egui::Ui,
    graph: &Graph,
    index: usize,
    project: &Project,
    revision: u64,
    state: &mut ViewState,
    selection: Option<&ObjectPath>,
    mini_toolbar: bool,
    fit: Option<(&novaplot_session::fit_workbench::FitWorkbench, f64)>,
    menu: &mut dyn FnMut(&mut egui::Ui, &ObjectPath),
) -> Vec<ViewEvent> {
    let mut events = Vec::new();
    let seen = Some((graph.name.clone(), structure(graph)));
    if state.seen != seen {
        // Layers, plots or annotations were added, removed or reordered (delete, undo, a
        // script) or another graph is shown: indices held from earlier frames are stale.
        if state.seen.is_some() {
            state.drawing = None;
            state.zoom_from = None;
            state.menu_point = None;
            state.overlap = Default::default();
            state.renaming = None;
            state.editing = None;
            state.limit = None;
        }
        state.seen = seen;
    }
    if let Some(on) = ui.data(|d| d.get_temp::<bool>(wheel_pref_id())) {
        state.wheel_zooms_data = on;
    }
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let canvas = resp.rect;
    painter.rect_filled(canvas, 0.0, crate::theme::tokens(ui.ctx()).surround);
    if ui.input(|i| i.pointer.any_pressed()) {
        state.keys_here = resp.contains_pointer();
    }

    // The wheel (two-finger scroll) scrolls the page view, pinching zooms it; Ctrl/⌘ + wheel
    // zooms the axes under the pointer (below). With `wheel_zooms_data` the wheel zooms the
    // axes and Ctrl/⌘ + wheel the page view. Right, middle and Space+drag pan the page view.
    let mut data_zoom = None;
    if resp.hovered() && !crate::gestures::held_by_canvas(ui.ctx()) {
        let (zoom, scroll, cmd) =
            ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers.command));
        // egui turns Ctrl/⌘ + wheel into a zoom delta like a pinch; the modifier tells them
        // apart. The axes are not zoomed in the read-only presentation view.
        let edit = !state.read_only;
        if state.wheel_zooms_data && edit {
            if scroll.y != 0.0 {
                data_zoom = Some(f64::from((-scroll.y * 0.002).exp()));
            }
            if zoom != 1.0 {
                state.zoom = (state.zoom * zoom).clamp(0.1, 20.0);
            }
        } else if cmd && zoom != 1.0 && edit {
            // As fast as the plain wheel with `wheel_zooms_data` (egui: 1/200 per point).
            data_zoom = Some(f64::from(zoom.powf(-0.4)));
        } else {
            if zoom != 1.0 {
                state.zoom = (state.zoom * zoom).clamp(0.1, 20.0);
            }
            state.pan += scroll;
        }
    }
    let space = ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().egui_wants_keyboard_input();
    if resp.dragged_by(egui::PointerButton::Secondary)
        || resp.dragged_by(egui::PointerButton::Middle)
        || (space && resp.dragged_by(egui::PointerButton::Primary))
    {
        state.pan += resp.drag_delta();
    }
    if space && resp.hovered() {
        ui.ctx().set_cursor_icon(if resp.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }

    focus::follow(ui, graph, index, canvas, state);
    let preview = state.preview.as_ref().and_then(|g| {
        Some((
            g,
            state.preview_hover.generation(ui.ctx(), graph, revision)?,
        ))
    });
    let drawn = preview.map_or(graph, |(g, _)| g);
    let (page, k) = page_rect(canvas, drawn, state);
    let ppp = ui.ctx().pixels_per_point();
    let px_per_pt = f64::from(k * ppp);

    // Scene and raster, rebuilt only when something changed. The raster of a zoomed page has
    // a margin, so panning reuses it. While the view zoom changes (until it rests for
    // [`SETTLE`] seconds), the previous scene and raster stay, drawn scaled, and are rebuilt
    // at most every [`REFRESH`] seconds; the full-quality raster follows when the view rests.
    let now = ui.input(|i| i.time);
    let cache_id = resp.id.with("scene");
    let cache: Option<Cache> = ui.data(|d| d.get_temp(cache_id));
    let robust = fit.and_then(|(w, _)| {
        let row = w.current?;
        let t = w.rows.get(row)?;
        (!t.result.robust_weights.is_empty()).then_some((w.edit_id(), row, t))
    });
    let want = SceneKey {
        revision,
        graph: std::ptr::from_ref(graph).addr(),
        preview: preview.map(|(_, generation)| generation),
        px_per_pt,
        pick_plot: fit.map(|(w, _)| (w.target.layer, w.target.plot)),
        robust_preview: robust
            .map(|(edit, row, t)| (edit, row, t.result.robust_weights.as_ptr().addr())),
    };
    // A change of the drawing area's size counts as moving too: while the workspace canvas
    // zooms above 100 % the frame grows in every pass, and rebuilding the full-quality
    // raster each time made the zoom lag.
    let view = (state.zoom, state.pan, canvas.size());
    let moved_at = match &cache {
        Some(c) if c.view != view => now,
        Some(c) => c.moved_at,
        None => f64::NEG_INFINITY,
    };
    let moving = now - moved_at < SETTLE;
    let max_px = max_side(ui.ctx());
    // The previous raster may stand in for a new one while the view moves, if it is recent,
    // or still covers the view at no less than half (no more than twice) the resolution.
    let quick = |r: &Raster| {
        moving
            && (now - r.made < REFRESH
                || visible_region(page, canvas, k, r.built.page(), px_per_pt, max_px).is_some_and(
                    |(region, s)| {
                        covers(r.region, region) && (0.5..=2.0).contains(&(s / r.px_per_pt))
                    },
                ))
    };
    let (key, built) = match &cache {
        Some(c) if c.key == want => (want, c.built.clone()),
        Some(c)
            if c.key.revision == want.revision
                && c.key.graph == want.graph
                && c.key.preview == want.preview
                && c.key.pick_plot == want.pick_plot
                && c.key.robust_preview == want.robust_preview
                && c.raster.as_ref().is_some_and(quick) =>
        {
            (c.key, c.built.clone())
        }
        _ => {
            let start = std::time::Instant::now();
            let dimmed = robust.map_or_else(Vec::new, |(_, _, t)| {
                t.point_indices
                    .iter()
                    .zip(&t.result.robust_weights)
                    .filter_map(|(&i, &weight)| (weight < 0.5).then_some(i))
                    .collect()
            });
            let built = Arc::new(Built::with_picks(
                drawn,
                project,
                px_per_pt,
                want.pick_plot,
                dimmed,
            ));
            state.preview_hover.last_build = start.elapsed();
            (want, built)
        }
    };
    let mut stale = key != want;
    let mut next = cache.as_ref().and_then(|c| c.next.clone());
    let old_raster = cache.and_then(|c| c.raster);
    let raster =
        visible_region(page, canvas, k, built.page(), px_per_pt, max_px).and_then(|(region, s)| {
            let page_pt = built.page();
            let mut held = old_raster.clone().filter(|r| Arc::ptr_eq(&r.built, &built));
            // A margin raster finished in the background takes over if it shows more.
            if let Some(n) = next.take_if(|n| n.ready())
                && n.is_for(&built, s)
                && (covers(n.region, region)
                    || held.as_ref().is_none_or(|r| {
                        r.px_per_pt != s || coverage(n.region, region) > coverage(r.region, region)
                    }))
                && let Some(image) = n.take()
                && let Some(mut r) = old_raster.clone()
            {
                r.texture.set(image, TextureOptions::LINEAR);
                held = Some(Raster {
                    built: built.clone(),
                    region: n.region,
                    px_per_pt: s,
                    texture: r.texture,
                    made: now,
                });
            }
            if let Some(r) = &held {
                if r.px_per_pt == s {
                    let pending = next.as_ref().is_some_and(|n| n.is_for(&built, s));
                    let mut prefetch = || {
                        if !pending {
                            let wide = with_margin(region, s, page_pt, max_px);
                            next = Some(Prefetch::start(ui.ctx(), &built, wide, s));
                        }
                    };
                    if covers(r.region, region) {
                        // Near the edge of the margin: make the next raster meanwhile.
                        let inner = region
                            .inflate(
                                region.width() * MARGIN / 2.0,
                                region.height() * MARGIN / 2.0,
                            )
                            .intersect(page_pt);
                        if !covers(r.region, inner) {
                            prefetch();
                        }
                        return Some(r.clone());
                    }
                    // Just past the edge: keep it for the few frames until the next one is
                    // ready instead of rasterising while the frame waits.
                    if pending || coverage(r.region, region) >= 0.75 {
                        prefetch();
                        return Some(r.clone());
                    }
                }
                // Same scene, other resolution: zooming.
                if r.px_per_pt != s && quick(r) {
                    stale = true;
                    return Some(r.clone());
                }
            }
            let region = with_margin(region, s, built.page(), max_px);
            let img = rasterize(&built.scene.scene, region, s)?;
            let image = ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.data(),
            );
            let texture = match old_raster.clone() {
                Some(mut r) => {
                    r.texture.set(image, TextureOptions::LINEAR);
                    r.texture
                }
                None => ui
                    .ctx()
                    .load_texture("graph_view", image, TextureOptions::LINEAR),
            };
            Some(Raster {
                built: built.clone(),
                region,
                px_per_pt: s,
                texture,
                made: now,
            })
        });
    if stale {
        // Come back for the full-quality raster when the view rests.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(SETTLE));
    }
    ui.data_mut(|d| {
        d.insert_temp(
            cache_id,
            Cache {
                key,
                built: built.clone(),
                raster: raster.clone(),
                view,
                moved_at,
                next,
            },
        );
        if key.preview.is_none() {
            d.insert_temp(shared_id(index), (key.revision, built.clone()));
        }
    });
    if state.read_only && state.accepts_drops {
        frame_drops::remember(ui.ctx(), index, page, k, &built);
    }

    let to_pt = |p: Pos2| {
        Point::new(
            f64::from((p.x - page.min.x) / k),
            f64::from((p.y - page.min.y) / k),
        )
    };
    let to_screen = |p: Point| Pos2::new(page.min.x + p.x as f32 * k, page.min.y + p.y as f32 * k);

    // Page with drop shadow, then the raster.
    painter.add(
        crate::theme::tokens(ui.ctx())
            .page_shadow()
            .as_shape(page, 0),
    );
    let raster_rect = |r: &Raster| {
        let min = to_screen(r.region.origin());
        let snap = |v: f32| (v * ppp).round() / ppp;
        Rect::from_min_size(
            Pos2::new(snap(min.x), snap(min.y)),
            Vec2::new(r.region.width() as f32, r.region.height() as f32) * k,
        )
    };

    let tol = f64::from(HIT_TOLERANCE / k);
    let pick = |pos: Pos2| built.pick(to_pt(pos), tol);
    let picker_took = if !state.read_only {
        state.overlap.show(
            ui,
            &resp,
            &built,
            graph,
            project,
            revision,
            selection,
            &state.also_selected,
            !space && state.tool == Tool::Select && fit.is_none(),
            &to_pt,
            &to_screen,
            tol,
            &mut events,
        )
    } else {
        state.overlap = Default::default();
        false
    };
    let accent = crate::theme::tokens(ui.ctx()).selected_outline;
    let screen_rect = |r: kurbo::Rect| {
        Rect::from_min_max(to_screen(r.origin()), to_screen(Point::new(r.x1, r.y1)))
    };

    let foreground =
        selection_draw::foreground(graph, state, selection, &crate::theme::tokens(ui.ctx()), k);
    let plots = emphasis::selected_plots(selection.into_iter().chain(&state.also_selected));
    if let Some(r) = &raster {
        let selected = (!foreground.plots.is_empty()
            || !foreground.rows.is_empty()
            || foreground.preview.is_some()
            || !foreground.related.is_empty())
        .then(|| {
            emphasis::redraw_plots(ui, resp.id.with("selection"), r, drawn, project, foreground)
        })
        .flatten();
        painter.image(
            selected.as_ref().unwrap_or(&r.texture).id(),
            raster_rect(r),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    // The focused layer (SI-04): the rest of the page veiled.
    if let Some(f) = &state.focus
        && let Some(r) = focus::focus_bounds(&built, graph, f.layer)
    {
        let tokens = crate::theme::tokens(ui.ctx());
        focus::veil(
            &painter,
            page,
            screen_rect(r),
            tokens.surround.gamma_multiply(state.dim_opacity),
        );
    }

    let related = crate::theme::tokens(ui.ctx()).related;
    selection_draw::overlays(
        &painter,
        &built,
        graph,
        state,
        selection,
        &plots,
        &to_screen,
        &screen_rect,
    );

    if let Some((w, threshold)) = fit
        && !picker_took
        && fit_overlay::show(
            ui,
            &cursor::Canvas {
                resp: &resp,
                painter: &painter,
                layers: &built.scene.layers,
                to_pt: &to_pt,
                to_screen: &to_screen,
            },
            (drawn, project, revision),
            (w, threshold),
            &built.scene.pick_points,
            &mut events,
        )
    {
        state.hovered_plot = None;
        crate::mini_toolbar::publish(ui.ctx(), index, None);
        return events;
    }

    // End handles of the selected annotation.
    let selected_shape = selection
        .and_then(|s| s.0.first()?.strip_prefix("shape:")?.parse::<usize>().ok())
        .and_then(|i| Some((i, shape_points(graph, &built, i)?)))
        .filter(|_| !state.tool.draws());
    if let Some((_, (p0, p1))) = selected_shape {
        for p in [p0, p1] {
            annotate::paint_handle(&painter, to_screen(p), accent);
        }
        if let Some(pos) = resp.hover_pos()
            && [p0, p1]
                .iter()
                .any(|p| to_screen(*p).distance(pos) <= annotate::HANDLE_RADIUS)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }
    let curves = (state.tool.draws()
        || state.cursor.mode != CursorMode::Off
        || selected_shape.is_some()
        || !state.row_marks.is_empty())
    .then(|| cursor::cached_curves(ui.ctx(), resp.id.with("curves"), revision, graph, project));
    let curves: &[Curve] = curves.as_deref().map_or(&[], |c| c.as_slice());

    selection_draw::linked_rows(&painter, &built, state, curves, &to_screen, related);

    // Drawing tools, then the data reader and cursors take over hover, clicks and drags they
    // use. Space+drag only pans the page view.
    let taken = if space || picker_took {
        cursor::Taken {
            hover: true,
            click: true,
            drag: true,
        }
    } else if state.tool == Tool::Zoom {
        zoom_tool(
            ui,
            &resp,
            &painter,
            graph,
            &built.scene.layers,
            state,
            (&to_pt, &to_screen, k),
            &mut events,
        );
        cursor::Taken {
            hover: true,
            click: true,
            drag: true,
        }
    } else if state.tool.draws() && !state.read_only {
        draw_tool(
            ui,
            &resp,
            &painter,
            &built,
            curves,
            state,
            (&to_pt, &to_screen, k),
            &mut events,
        );
        cursor::Taken {
            hover: true,
            click: true,
            drag: true,
        }
    } else if state.cursor.mode == CursorMode::Off {
        cursor::Taken::default()
    } else {
        let canvas = cursor::Canvas {
            resp: &resp,
            painter: &painter,
            layers: &built.scene.layers,
            to_pt: &to_pt,
            to_screen: &to_screen,
        };
        cursor::show(
            ui,
            &canvas,
            curves,
            &mut state.cursor,
            selection,
            &mut events,
        )
    };
    // Read-only: nothing besides the tools reacts to the pointer.
    let taken = if state.read_only {
        cursor::Taken {
            hover: true,
            click: true,
            drag: true,
        }
    } else {
        taken
    };
    // Points: the box and click of Select points (and the reader), the hover read-out.
    let hover_source = (state.read_only && state.accepts_drops) || !taken.hover;
    let taken = point_select::show(
        ui,
        &cursor::Canvas {
            resp: &resp,
            painter: &painter,
            layers: &built.scene.layers,
            to_pt: &to_pt,
            to_screen: &to_screen,
        },
        &point_select::Source {
            graph,
            project,
            revision,
        },
        curves,
        state,
        taken,
        &mut events,
    );

    // Hover highlight and tooltip naming the part under the pointer.
    // The plot under the pointer, by its curve or its legend entry (SI-01). A view-only
    // frame on the canvas has its own hover area on top, so there the pointer is taken as it
    // is over the graph's layer.
    let over = resp.hover_pos().or_else(|| {
        let p = ui.ctx().pointer_hover_pos()?;
        (state.read_only && ui.rect_contains_pointer(resp.rect)).then_some(p)
    });
    state.hovered_plot = over.filter(|_| hover_source).and_then(|pos| {
        let path = pick(pos)?;
        plot_at(&path).or_else(|| match path.0.as_slice() {
            [l, s] if s == "legend" => {
                let host = l.strip_prefix("layer:")?.parse().ok()?;
                built.legend_rows(graph, host)?.plot_at(to_pt(pos).y)
            }
            _ => None,
        })
    });
    if !taken.hover
        && let Some(pos) = resp.hover_pos()
        && let Some(path) = pick(pos)
    {
        if selection != Some(&path)
            && let Some(selected) = selection
            && state.also_selected.is_empty()
            && ui.input(|i| i.modifiers.alt && !i.pointer.any_down())
        {
            paint_distances(&painter, &built, selected, &path, &to_screen, related);
        }
        let name = ObjectNames::new(graph, project).breadcrumb(&path);
        // On a plot: its data and the nearest point (as the data reader snaps).
        let plot_info = plot_at(&path).and_then(|(li, pi)| {
            let plot = graph.layers.get(li)?.plots.get(pi)?;
            let curves =
                cursor::cached_curves(ui.ctx(), resp.id.with("curves"), revision, graph, project);
            let point = cursor::hover_point(&curves, &built.scene.layers, li, pi, to_pt(pos));
            Some((crate::plot_setup::plot_data_text(project, plot), point))
        });
        let tip = match (path.0.as_slice(), state.wheel_zooms_data) {
            ([l], _) if l.starts_with("layer:") => {
                "Click to select · double-click to show the full data · right-click for actions · drag to pan · Shift+drag to move the layer · Ctrl/⌘+wheel to zoom axes"
            }
            ([_, l], _) if l == "legend" => {
                "Click a sample to hide or show its plot · double-click a name to rename · drag to move"
            }
            _ if TextEditing::start(graph, &path, kurbo::Rect::ZERO, Point::ZERO).is_some() => {
                "Click to select · double-click to edit the text here (Enter keeps, Shift+Enter new line, Esc cancels) · right-click for actions · drag to move"
            }
            (_, true) => {
                "Click to select · double-click to format · right-click for actions · drag to move or pan · Shift+drag to move the layer · wheel to zoom axes"
            }
            (_, false) => {
                "Click to select · double-click to format · right-click for actions · drag to move or pan · Shift+drag to move the layer · Ctrl/⌘+wheel to zoom axes"
            }
        };
        resp.clone().on_hover_ui_at_pointer(|ui| {
            ui.label(egui::RichText::new(name).strong());
            if let Some((data, point)) = &plot_info {
                ui.label(data);
                if let Some(point) = point {
                    ui.label(egui::RichText::new(point).monospace());
                }
            }
            ui.label(egui::RichText::new(tip).weak().small());
        });
    }

    // Selection. A click on a legend sample hides or shows its plot; a double-click on the
    // empty plot area shows the full data, on a legend entry renames its plot.
    if !taken.click && (resp.clicked() || resp.double_clicked()) {
        let pos = resp.interact_pointer_pos();
        let path = pos
            .and_then(|pos| built.click_target(to_pt(pos), tol))
            .unwrap_or_else(ObjectPath::root);
        state.overlap.location = pos.filter(|_| plot_at(&path).is_some()).map(to_pt);
        // A click on the selected first or last tick label opens a field to type that axis
        // limit (a double-click still formats the labels).
        if resp.clicked()
            && let Some(pos) = pos
        {
            state.limit = (!resp.double_clicked() && selection == Some(&path))
                .then(|| axis_drag::limit_at(graph, &built, &path, to_pt(pos)))
                .flatten();
        }
        let entry = pos.and_then(|pos| {
            let host: usize = match path.0.as_slice() {
                [l, s] if s == "legend" => l.strip_prefix("layer:")?.parse().ok()?,
                _ => return None,
            };
            let rows = built.legend_rows(graph, host)?;
            let p = to_pt(pos);
            if p.x >= rows.rect.x1 - rows.pad {
                return None;
            }
            Some((rows.plot_at(p.y)?, rows.on_sample(p.x), rows.text_rect(p.y)))
        });
        // A double-click on a title or annotation text edits it in place.
        let text_edit = pos
            .filter(|_| resp.double_clicked())
            .and_then(|pos| TextEditing::start(graph, &path, built.rect_of(&path)?, to_pt(pos)));
        match (pos, entry) {
            (Some(_), Some(((l, pi), true, _))) => {
                if let Some(plot) = graph.layers.get(l).and_then(|layer| layer.plots.get(pi)) {
                    state.shape_drags += 1;
                    events.push(ViewEvent::Set {
                        path: layer_path(l).child(format!("plot:{pi}")),
                        key: "visible",
                        value: Value::Bool(!plot.visible),
                        merge: format!("visible:{l}:{pi}:{}", state.shape_drags),
                        label: if plot.visible {
                            "Hide plot"
                        } else {
                            "Show plot"
                        },
                    });
                }
            }
            (Some(_), Some(((l, pi), false, at))) if resp.double_clicked() => {
                if let Some(plot) = graph.layers.get(l).and_then(|layer| layer.plots.get(pi)) {
                    let name = plot.display_name(project);
                    state.renaming = Some(Rename {
                        layer: l,
                        plot: pi,
                        text: name.clone(),
                        original: name,
                        at,
                        focus: true,
                    });
                }
            }
            (_, Some(((layer, plot), false, _))) => events.push(ViewEvent::Select(
                layer_path(layer).child(format!("plot:{plot}")),
            )),
            _ if text_edit.is_some() => {
                state.renaming = None;
                state.editing = text_edit;
                events.push(ViewEvent::Select(path));
            }
            (Some(pos), _) if resp.double_clicked() && path.0.len() == 1 => {
                match path.0[0]
                    .strip_prefix("layer:")
                    .and_then(|l| l.parse::<usize>().ok())
                {
                    Some(li) if li < built.scene.layers.len() && li < graph.layers.len() => {
                        state.shape_drags += 1;
                        let merge = format!("rescale:{li}:{}", state.shape_drags);
                        events.push(ViewEvent::Select(path.clone()));
                        events.extend(rescale_events(graph, &built.scene.layers, li, &merge));
                    }
                    _ => events.push(ViewEvent::Format(path, pos)),
                }
            }
            (Some(pos), _) if resp.double_clicked() => events.push(ViewEvent::Format(path, pos)),
            _ => events.push(ViewEvent::Select(path)),
        }
    }

    // Renaming a plot over its legend entry: Enter or a click elsewhere keeps the name, Esc
    // cancels.
    if let Some(r) = state.renaming.as_mut() {
        let at = Rect::from_min_max(
            to_screen(r.at.origin()),
            to_screen(Point::new(r.at.x1, r.at.y1)),
        )
        .expand(2.0);
        let edit = ui.put(
            at,
            egui::TextEdit::singleline(&mut r.text)
                .id(resp.id.with("rename"))
                .desired_width(at.width()),
        );
        if r.focus {
            edit.request_focus();
            r.focus = false;
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc || edit.lost_focus() {
            let r = state.renaming.take();
            if let Some(r) = r.filter(|r| !esc && r.text != r.original) {
                state.shape_drags += 1;
                events.push(ViewEvent::Set {
                    path: layer_path(r.layer).child(format!("plot:{}", r.plot)),
                    key: "name",
                    value: Value::Text(r.text),
                    merge: format!("rename:{}:{}:{}", r.layer, r.plot, state.shape_drags),
                    label: "Rename plot",
                });
            }
        }
    }

    // Editing a text in place: Enter or a click elsewhere keeps it (one undo step), Esc
    // cancels.
    if let Some(e) = state.editing.as_mut() {
        match e.show(ui, resp.id.with("text_edit"), &to_screen, k) {
            Outcome::Editing => {}
            Outcome::Cancel => state.editing = None,
            Outcome::Commit(text) => {
                if let Some(e) = state.editing.take()
                    && text != e.original
                {
                    state.shape_drags += 1;
                    events.push(ViewEvent::Set {
                        merge: format!("text:{}:{}", e.path, state.shape_drags),
                        path: e.path,
                        key: "text",
                        value: Value::Text(text),
                        label: "Edit text",
                    });
                }
            }
        }
    }

    axis_drag::show_limit(ui, resp.id.with("limit"), state, &to_screen, &mut events);

    // Arrow keys move the selected text, legend, annotation or layer by 1 pt (Shift: 10 pt);
    // presses on the same part merge into one undo step. The cursors take them first.
    if !state.read_only
        && state.keys_here
        && state.tool == Tool::Select
        && state.cursor.mode == CursorMode::Off
        && !ui.ctx().egui_wants_keyboard_input()
        && let Some(sel) = selection
        && moves_by_keys(sel)
    {
        let (dx, dy) = ui.input_mut(|i| {
            let mut d = (0.0, 0.0);
            for (key, (x, y)) in [
                (egui::Key::ArrowLeft, (-1.0, 0.0)),
                (egui::Key::ArrowRight, (1.0, 0.0)),
                (egui::Key::ArrowUp, (0.0, -1.0)),
                (egui::Key::ArrowDown, (0.0, 1.0)),
            ] {
                // Shift first: the plain pattern also matches Shift+arrow.
                for (m, step) in [(egui::Modifiers::SHIFT, 10.0), (egui::Modifiers::NONE, 1.0)] {
                    while i.consume_key(m, key) {
                        d.0 += x * step;
                        d.1 += y * step;
                    }
                }
            }
            d
        });
        if dx != 0.0 || dy != 0.0 {
            // Every selected part that can move does, as one undo step. A part of a part
            // that moves too (the legend of a selected layer) is carried along, not moved twice.
            let merge = format!("nudge:{sel}");
            let all: Vec<&ObjectPath> = std::iter::once(sel).chain(&state.also_selected).collect();
            for part in &all {
                let carried = all.iter().any(|o| o != part && part.starts_with(o));
                if moves_by_keys(part) && !carried {
                    events.extend(nudge_events(
                        graph,
                        &built.scene.layers,
                        built.page(),
                        part,
                        (dx, dy),
                        &merge,
                    ));
                }
            }
        }
    }

    // Right-click: select the part under the pointer and show its context menu.
    if resp.secondary_clicked() && !state.read_only && !picker_took {
        let path = resp
            .interact_pointer_pos()
            .and_then(pick)
            .unwrap_or_else(ObjectPath::root);
        state.menu_target = path.clone();
        state.overlap.location = resp
            .interact_pointer_pos()
            .filter(|_| plot_at(&path).is_some())
            .map(to_pt);
        // In the data reader the menu offers to label the point under the pointer; there and
        // on a plot it offers to go to the point's worksheet row.
        let reader = state.cursor.mode == CursorMode::Reader;
        state.menu_point = resp.interact_pointer_pos().and_then(|pos| {
            if reader {
                let h = cursor::snap(curves, &built.scene.layers, to_pt(pos))?;
                let c = &curves[h.curve];
                return Some((c.layer, c.plot, c.rows[h.index]));
            }
            let (li, pi) = plot_at(&path)?;
            let curves =
                cursor::cached_curves(ui.ctx(), resp.id.with("curves"), revision, graph, project);
            cursor::point_row(&curves, &built.scene.layers, li, pi, to_pt(pos))
        });
        let selected_bar = path.0.last().is_some_and(|s| s == "color_bar")
            && selection.is_some_and(|s| s.0.last().is_some_and(|p| p == "color_bar"))
            && (selection == Some(&path) || state.also_selected.contains(&path));
        if !selected_bar {
            events.push(ViewEvent::Select(path));
        }
    }
    let target = state.menu_target.clone();
    let menu_point = state.menu_point;
    let menu_annotates = state.cursor.mode == CursorMode::Reader;
    if !state.read_only && !picker_took {
        let view: &ViewState = state;
        let popup = egui::Popup::context_menu(&resp);
        let popup = if target.0.last().is_some_and(|s| s == "color_bar") {
            popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        } else {
            popup
        };
        popup.show(|ui| {
        point_select::menu(ui, view, &mut events);
        ui.label(
            egui::RichText::new(ObjectNames::new(graph, project).breadcrumb(&target))
                .weak()
                .small(),
        );
        if let Some((layer, plot, row)) = menu_point {
            if menu_annotates
                && ui
                    .button("Annotate this point")
                    .on_hover_text("Label this data point with a callout showing its X and Y. The callout stays on the point when the axes change; edit its text by double-clicking it.")
                    .clicked()
            {
                events.push(ViewEvent::AnnotatePoint { layer, plot, row });
                ui.close();
            }
            if ui
                .button(format!("Go to row {}", row + 1))
                .on_hover_text("Open the worksheet of this plot with the row of this point selected.")
                .clicked()
            {
                events.push(ViewEvent::GoToRow { layer, plot, row });
                ui.close();
            }
            ui.separator();
        }
        menu(ui, &target);
    });
    }

    // Dragging: the selected plot (by its curve or legend entry) is picked up for drag and
    // drop; otherwise move texts and legends, or pan the layer data.
    let layers = &built.scene.layers;
    let drag_id = resp.id.with("drag");
    let shift = ui.input(|i| i.modifiers.shift);

    // Handles of the selected layer or page (resize at the corners and edges) or text (font
    // size at the corners, rotation above), and the Shift hint for moving layers.
    let handles = selection
        .filter(|_| !state.tool.draws())
        .and_then(|s| Handles::of(graph, &built, s));
    if let Some(h) = &handles {
        h.paint(&painter, &to_screen, accent);
    }
    let mut hint = None;
    if !state.tool.draws()
        && !state.read_only
        && let Some(pos) = resp.hover_pos()
    {
        if let Some((icon, text)) = handles.as_ref().and_then(|h| h.hover(pos, &to_screen)) {
            ui.ctx().set_cursor_icon(icon);
            hint = Some(text.to_owned());
        } else if pick(pos).is_some_and(|p| p.0.last().is_some_and(|s| s == "color_bar")) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            hint = Some("Drag to move the colour bar".to_owned());
        } else if !shift
            && let Some(path) = pick(pos)
            && let Some((icon, text)) = axis_drag::hover(graph, layers, &path, to_pt(pos))
        {
            ui.ctx().set_cursor_icon(icon);
            hint = Some(text.to_owned());
        } else if shift
            && !pick(pos).is_some_and(|p| moves_itself(&p))
            && let Some(li) = layer_at(graph, layers, to_pt(pos))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
            hint = Some(
                if graph.panel_grid().is_some_and(|grid| grid.contains(&li)) {
                    "Shift+drag: swap with another panel or move freely"
                } else {
                    "Shift+drag: move layer"
                }
                .to_owned(),
            );
        }
    }
    ui.data_mut(|d| d.insert_temp(gesture_hint_id(), hint));
    publish_coords(
        ui.ctx(),
        resp.id,
        graph,
        layers,
        resp.hover_pos().map(to_pt),
    );

    // A box on empty page space, or one of several selected parts, is select_box.rs's drag
    // (not on a handle).
    let origin = ui.input(|i| i.pointer.press_origin());
    // Canvas frames have no part selection. Pick up the curve or legend row directly,
    // leaving all the editing gestures below disabled.
    if state.read_only && state.accepts_drops {
        dnd::follow_source(&resp, || {
            let origin = origin?;
            let path = pick(origin)?;
            let (layer, plot) = picked_plot(&built, graph, &path, to_pt(origin))?;
            Some(Payload::Plot {
                graph: index,
                layer,
                plot,
            })
        });
    }
    let on_grip = |o: Pos2| {
        handles
            .as_ref()
            .is_some_and(|h| h.hover(o, &to_screen).is_some())
            || selected_shape.is_some_and(|(_, (p0, p1))| {
                [p0, p1]
                    .iter()
                    .any(|p| to_screen(*p).distance(o) <= annotate::HANDLE_RADIUS)
            })
    };
    let multi = !taken.drag
        && origin.is_some_and(|o| !on_grip(o))
        && select_box::start(
            ui,
            &resp,
            graph,
            selection,
            state,
            origin.and_then(pick).as_ref(),
            origin.map_or(Point::ZERO, to_pt),
            shift,
            &mut events,
        );
    if !taken.drag
        && !multi
        && resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
        let picked = pick(origin);
        let handle = handles
            .as_ref()
            .and_then(|h| h.drag_at(graph, origin, (&to_pt, &to_screen, k)));
        let shape = if handle.is_some() {
            None
        } else {
            shape_drag(
                graph,
                &built,
                selected_shape,
                picked.as_ref(),
                origin,
                &to_screen,
            )
        };
        if let Some(Drag::Shape { index, .. }) = &shape {
            state.shape_drags += 1;
            if selection.is_none_or(|s| s.0.first() != Some(&format!("shape:{index}"))) {
                events.push(ViewEvent::Select(annotation_path(*index)));
            }
        }
        // Shift+drag moves: texts and legends as usual, anything else in a layer moves it.
        let mut moved = match (handle, shift) {
            (Some(d), _) => Some(d),
            _ if shape.is_some() => None,
            (None, true)
                if picked
                    .as_ref()
                    .is_some_and(|p| p.0.last().is_some_and(|s| s == "color_bar")) =>
            {
                None
            }
            (None, true) => match picked.as_ref().filter(|p| moves_itself(p)) {
                Some(p) => start_drag(graph, p, layers, to_pt(origin)),
                None => layer_at(graph, layers, to_pt(origin))
                    .and_then(|li| layer_drag(graph, li, None)),
            },
            (None, false) => None,
        };
        if shift
            && let Some(Drag::Layer {
                layer,
                grip: None,
                panel_origin,
                ..
            }) = &mut moved
            && graph.panel_grid().is_some_and(|grid| grid.contains(layer))
        {
            *panel_origin = Some(origin);
        }
        if moved.as_ref().is_some_and(|d| {
            matches!(
                d,
                Drag::Layer { .. }
                    | Drag::Page { .. }
                    | Drag::TextSize { .. }
                    | Drag::TextRotate { .. }
            )
        }) {
            state.shape_drags += 1;
        }
        let drag = match plot_drag_source(&built, graph, selection, picked.as_ref(), to_pt(pos)) {
            _ if shape.is_some() => shape,
            _ if moved.is_some() => moved,
            _ if picked
                .as_ref()
                .is_some_and(|p| p.0.last().is_some_and(|s| s == "color_bar")) =>
            {
                picked
                    .as_ref()
                    .and_then(|p| color_bar::BarDrag::new(graph, &built, p))
                    .map(Drag::ColorBar)
            }
            Some((layer, plot)) => {
                dnd::start(
                    ui.ctx(),
                    Payload::Plot {
                        graph: index,
                        layer,
                        plot,
                    },
                );
                None
            }
            None => picked.and_then(|path| {
                axis_drag::start(graph, layers, &path, to_pt(origin))
                    .or_else(|| start_drag(graph, &path, layers, to_pt(pos)))
            }),
        };
        // The Pan, Zoom and Select tools choose what a plain drag in the plot area does.
        let drag = axis_drag::plain(drag, plain_drag(ui.ctx()), state, to_pt(origin));
        // Every gesture is its own undo step (shape and layer drags are counted above).
        if matches!(
            drag,
            Some(
                Drag::ColorBar(_)
                    | Drag::Text { .. }
                    | Drag::Legend { .. }
                    | Drag::Pan { .. }
                    | Drag::Axis(_)
            )
        ) {
            state.shape_drags += 1;
        }
        if let Some(Drag::ColorBar(bar)) = &drag
            && selection != Some(&bar.path)
        {
            events.push(ViewEvent::Select(bar.path.clone()));
        }
        let start = drag.as_ref().and_then(|d| snap::start(graph, &built, d));
        ui.data_mut(|d| d.insert_temp::<Option<snap::SnapStart>>(drag_id.with("snap"), start));
        let key = (graph.name.clone(), structure(graph));
        let held: HeldDrag = drag.map(|d| (key, d));
        ui.data_mut(|d| d.insert_temp::<HeldDrag>(drag_id, held));
    }
    // The graph changed under a drag in progress: drop it rather than move another part.
    if let Some(Some((key, _))) = ui.data(|d| d.get_temp::<HeldDrag>(drag_id))
        && (key.0 != graph.name || key.1 != structure(graph))
    {
        ui.data_mut(|d| d.remove_temp::<HeldDrag>(drag_id));
    }

    if !state.read_only && resp.contains_pointer() {
        let target = frame_drops::Target::new(page, k, &built);
        if let Some(action) = target.show_drop(
            ui,
            &painter,
            (graph, index, project),
            (revision, selection.and_then(plot_at)),
            None,
        ) {
            events.push(ViewEvent::Drop(action));
        }
    }
    let released = resp.drag_stopped_by(egui::PointerButton::Primary);
    if (resp.dragged_by(egui::PointerButton::Primary) || released)
        && let Some(Some((_, drag))) = ui.data(|d| d.get_temp::<HeldDrag>(drag_id))
    {
        let panel_origin = match &drag {
            Drag::Layer { panel_origin, .. } => *panel_origin,
            _ => None,
        };
        if (!released || panel_origin.is_some())
            && let Some(pos) = resp.interact_pointer_pos()
            && let Some(origin) = panel_origin.or_else(|| ui.input(|i| i.pointer.press_origin()))
        {
            let total = pos - origin;
            let target = match drag {
                Drag::Layer {
                    layer,
                    panel_origin: Some(_),
                    ..
                } if resp.rect.contains(pos) => {
                    panel_target(graph, layers, layer, to_pt(pos), &to_screen)
                }
                _ => None,
            };
            // Moved texts, legends and layers snap to the other parts (not with Alt/Option).
            let snapping = snap::snap_parts(ui.ctx()) && !ui.input(|i| i.modifiers.alt);
            let total =
                match ui.data(|d| d.get_temp::<Option<snap::SnapStart>>(drag_id.with("snap"))) {
                    Some(Some(start)) if snapping && target.is_none() => {
                        let (total, guides) = snap::snapped_total(&start, total, k);
                        snap::paint(&painter, &guides, &to_screen, accent);
                        total
                    }
                    _ => total,
                };
            if let Drag::Shape {
                index,
                end,
                original,
                from,
            } = &drag
            {
                let m = ui.input(|i| i.modifiers);
                let ctx = ShapeDrag {
                    built: &built,
                    curves,
                    k,
                    shift: m.shift,
                    alt: m.alt,
                };
                let (a, snapped) = ctx.moved(original, *end, *from, total);
                if let Some(p) = snapped {
                    annotate::paint_snap(&painter, to_screen(p), accent);
                }
                events.push(ViewEvent::SetAnnotation {
                    index: *index,
                    annotation: a,
                    merge: format!(
                        "{}:shape:{index}:{}",
                        if end.is_some() { "reshape" } else { "move" },
                        state.shape_drags
                    ),
                });
            } else if let Drag::Layer {
                layer, rect, grip, ..
            } = &drag
            {
                let rect = match grip {
                    Some(g) => layer_resized(*rect, *g, total, page, shift),
                    None => layer_rect(*rect, None, total, page, shift),
                };
                if let Some((to, r)) = target {
                    dnd::highlight(&painter, r, accent);
                    if released {
                        events.push(ViewEvent::Drop(DropAction::SwapLayers {
                            graph: index,
                            from: *layer,
                            to,
                        }));
                    }
                }
                if panel_origin.is_some() && !released {
                    paint_panel_ghost(&painter, page, rect, accent);
                } else if target.is_none() {
                    set_layer_rect(*layer, rect, grip.is_some(), state.shape_drags, &mut events);
                }
            } else if let Some(ev) = grip_events(&drag, total, k, shift, state.shape_drags) {
                events.extend(ev);
            } else {
                drag_events(&drag, total, (k, page), state.shape_drags, &mut events);
            }
        }
    }
    if resp.drag_stopped() {
        ui.data_mut(|d| d.remove_temp::<HeldDrag>(drag_id));
        ui.data_mut(|d| d.remove_temp::<Option<snap::SnapStart>>(drag_id.with("snap")));
    }
    select_box::update(
        ui,
        &resp,
        &painter,
        &built,
        graph,
        index,
        (&to_pt, &to_screen),
        accent,
        &mut events,
    );
    // A zoom box started by a plain drag with the select tool (see `plain_drag`).
    if state.tool == Tool::Select && state.zoom_from.is_some() {
        zoom_box(
            ui,
            &resp,
            &painter,
            graph,
            layers,
            state,
            (&to_pt, &to_screen, k),
            &mut events,
        );
    }

    fit_overlay::show_dialog(ui, &painter, index, layers, &to_screen);
    if let Some((factor, pos)) = data_zoom.zip(resp.hover_pos()) {
        axis_drag::wheel_zoom(graph, layers, to_pt(pos), factor, k, &mut events);
    }
    // Where the mini toolbar goes (QOL-21): the selection's box on screen, and whether a
    // gesture or a text edit is going on (then it hides).
    let busy = state.read_only
        || state.editing.is_some()
        || state.renaming.is_some()
        || state.limit.is_some()
        || state.tool.draws()
        || resp.dragged()
        || resp.is_pointer_button_down_on();
    let anchor = selection.filter(|_| mini_toolbar && !busy).and_then(|sel| {
        toolbar::anchor(
            ui,
            &resp,
            &built,
            graph,
            sel,
            &state.also_selected,
            page,
            &screen_rect,
        )
    });
    crate::mini_toolbar::publish(ui.ctx(), index, anchor);
    // The focus buttons of the layer under the pointer or the focused one (SI-04).
    let areas: Vec<Rect> = layers.iter().map(|g| screen_rect(g.rect)).collect();
    focus::buttons(ui, canvas, graph, &areas, state);
    events
}
