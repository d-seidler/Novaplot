//! Multi-layer graphs: double-Y and multi-Y layers, stacked panels, panel grids and insets,
//! plotting columns as a double-Y graph, and axis breaks and tick-label rows. Each operation is
//! one undo step.

use novaplot_core::props::{ObjectPath, Value};
use novaplot_plot::{
    Axes, AxisBreak, AxisSide, Graph, Layer, NewLayer, PanelLabels, PlotKind, ReferenceAxis,
    ReferenceLine, SceneOptions, TickTableRow, build_scene,
};

use crate::{OpResult, Session};

/// Common panel grids offered as commands: (command id, rows, columns, link X, link Y).
pub const PANEL_LAYOUTS: &[(&str, usize, usize, bool, bool)] = &[
    ("graph.panels_2x1", 2, 1, true, false),
    ("graph.panels_1x2", 1, 2, false, true),
    ("graph.panels_2x2", 2, 2, true, true),
    ("graph.panels_3x1", 3, 1, true, false),
];

/// Axis side from its name (`bottom`, `left`, `top`, `right`, or `x` / `y`).
pub fn parse_side(name: &str) -> OpResult<AxisSide> {
    match name.trim().to_ascii_lowercase().as_str() {
        "bottom" | "x" => Ok(AxisSide::Bottom),
        "left" | "y" => Ok(AxisSide::Left),
        "top" => Ok(AxisSide::Top),
        "right" => Ok(AxisSide::Right),
        other => Err(format!(
            "Unknown axis \"{other}\": use bottom, left, top or right."
        )),
    }
}

/// `v` rounded to 3 significant digits, or to 3 digits of `width` where that is finer (a
/// narrow break far from zero, e.g. 1000.045 … 1000.055, keeps its ends apart).
fn round3(v: f64, width: f64) -> f64 {
    let exponent = |x: f64| x.abs().log10().floor();
    let e = exponent(v).min(exponent(width)) - 2.0;
    if !e.is_finite() {
        return v;
    }
    if e >= 0.0 {
        let step = 10f64.powf(e);
        return (v / step).round() * step;
    }
    format!("{v:.0$}", -e as usize).parse().unwrap_or(v)
}

/// The layer whose area layer `li` shares (itself if it has its own area).
pub fn area_host(g: &Graph, li: usize) -> usize {
    g.layers
        .get(li)
        .and_then(|l| Layer::linked(l.link_area, li))
        .unwrap_or(li)
}

/// Removes layer `li` from `g`, keeping the links of the other layers consistent: layers on its
/// area keep its position, and links to it are cleared. Annotations with a point in its data
/// or plot area go with it (they could not be drawn any more).
pub(crate) fn remove_layer(g: &mut Graph, li: usize) -> Layer {
    g.shapes
        .retain(|a| a.start.layer_index() != Some(li) && a.end.layer_index() != Some(li));
    let (left, top, width, height) = {
        let l = &g.layers[li];
        (l.left, l.top, l.width, l.height)
    };
    for (j, l) in g.layers.iter_mut().enumerate() {
        if Layer::linked(l.link_area, j) == Some(li) {
            (l.left, l.top, l.width, l.height) = (left, top, width, height);
        }
    }
    let removed = g.layers.remove(li);
    g.remap_layer_links(|i| match i.cmp(&li) {
        std::cmp::Ordering::Less => Some(i),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(i - 1),
    });
    removed
}

impl Session {
    /// Adds a reference line at `value` (data units) on `axis` to layer `layer` of graph
    /// `graph` as one undo step and selects it, e.g. at a cursor position.
    pub fn add_reference_line(
        &mut self,
        graph: usize,
        layer: usize,
        axis: ReferenceAxis,
        value: f64,
    ) -> OpResult {
        if !value.is_finite() {
            return Err("A reference line needs a finite value.".into());
        }
        self.graph(graph)?
            .layers
            .get(layer)
            .ok_or_else(|| format!("Layer {} does not exist.", layer.saturating_add(1)))?;
        let i = self.transact("Add reference line", None, |s| {
            let refs = &mut s.project.graphs[graph].layers[layer].references;
            refs.push(ReferenceLine::at(axis, value));
            Ok(refs.len() - 1)
        })?;
        self.select(graph, ObjectPath::parse(&format!("layer:{layer}/ref:{i}")))?;
        let name = if axis == ReferenceAxis::X { "X" } else { "Y" };
        Ok(format!(
            "Added a reference line at {name} = {}.",
            crate::format_number(value)
        ))
    }

    /// Adds a layer of `kind` to graph `graph` and selects it. Returns the layer index.
    pub fn add_layer(&mut self, graph: usize, kind: NewLayer) -> OpResult<usize> {
        let g = self.graph(graph)?;
        let kind = match kind {
            NewLayer::RightY { host } | NewLayer::Inset { host } if host >= g.layers.len() => {
                return Err(format!(
                    "Graph {} has no layer {} (it has {}).",
                    g.name,
                    host.saturating_add(1),
                    g.layers.len()
                ));
            }
            // A second Y axis belongs to the area, not to an overlay on it.
            NewLayer::RightY { host } => NewLayer::RightY {
                host: area_host(g, host),
            },
            k => k,
        };
        let (label, what) = match kind {
            NewLayer::RightY { .. } => ("Add right Y axis", "a layer with its own right Y axis"),
            NewLayer::Inset { .. } => ("Add inset", "an inset layer"),
            NewLayer::PanelBelow => ("Add panel", "a panel below, sharing the X axis"),
        };
        self.activate_graph(graph);
        let mut index = 0;
        self.transact(label, None, |s| {
            let g = &mut s.project.graphs[graph];
            index = g.add_layer(kind).ok_or("Invalid layer.")?;
            s.selection = ObjectPath::parse(&format!("layer:{index}"));
            Ok(format!(
                "Added {what} (layer {}). Drag columns onto it or move plots there.",
                index + 1
            ))
        })?;
        Ok(index)
    }

    /// Re-stacks the panels of graph `graph` top to bottom with a shared X range.
    pub fn stack_panels(&mut self, graph: usize) -> OpResult {
        let n = self.graph(graph)?.panels().len();
        self.transact("Stack panels", None, |s| {
            let g = &mut s.project.graphs[graph];
            let labels = g.panel_labels();
            g.stack_panels();
            // Panel labels follow the new order.
            let panels = g.panels();
            g.set_panel_labels(&panels, labels);
            Ok(format!("Stacked {n} panel(s) with a shared X axis."))
        })
    }

    /// Arranges the panels of graph `graph` in a grid of `rows` × `cols` (see
    /// [`Graph::arrange_panels`]), adding empty panels as needed. Panel labels the graph has
    /// are renumbered in grid order.
    pub fn arrange_panels(
        &mut self,
        graph: usize,
        rows: usize,
        cols: usize,
        link_x: bool,
        link_y: bool,
    ) -> OpResult {
        self.arrange_panels_labeled(graph, rows, cols, link_x, link_y, None)
    }

    /// [`Session::arrange_panels`] with panel labels (a), (b) … in `labels` at the top-left
    /// corner of each panel (see [`Graph::arrange_panels_labeled`]); `None` keeps the style of
    /// the labels the graph has, [`PanelLabels::None`] removes them.
    pub fn arrange_panels_labeled(
        &mut self,
        graph: usize,
        rows: usize,
        cols: usize,
        link_x: bool,
        link_y: bool,
        labels: Option<PanelLabels>,
    ) -> OpResult {
        self.graph(graph)?;
        if !(1..=10).contains(&rows) || !(1..=10).contains(&cols) {
            return Err("Rows and columns must be between 1 and 10.".into());
        }
        self.activate_graph(graph);
        self.transact("Arrange panels", None, |s| {
            let g = &mut s.project.graphs[graph];
            let panels = g.arrange_panels_labeled(rows, cols, link_x, link_y, labels);
            let rows = panels.len().div_ceil(cols);
            let links = match (link_x, link_y) {
                (true, true) => ", sharing X and Y",
                (true, false) => ", sharing X",
                (false, true) => ", sharing Y",
                (false, false) => "",
            };
            let labelled = match g.panel_labels() {
                PanelLabels::None => String::new(),
                style => format!(", labelled {}", style.label()),
            };
            Ok(format!(
                "Arranged {} panels in {rows} × {cols}{links}{labelled}. Drag columns onto the empty ones.",
                panels.len()
            ))
        })
    }

    /// The axis containing the selection, as (graph, layer, side).
    pub fn selected_axis(&self) -> Option<(usize, usize, AxisSide)> {
        let (g, li) = self.selected_layer()?;
        let segs = &self.selection.0;
        if segs.get(1).map(String::as_str) != Some("axes") {
            return None;
        }
        let side = parse_side(segs.get(2)?).ok()?;
        Some((g, li, side))
    }

    /// Adds a break leaving out `range` (data units) to an axis; `None` leaves out the middle
    /// 10 % of the current axis length. Selects the new break and returns its index.
    pub fn add_axis_break(
        &mut self,
        graph: usize,
        layer: usize,
        side: AxisSide,
        range: Option<(f64, f64)>,
    ) -> OpResult<usize> {
        let g = self.graph(graph)?;
        let l = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("Graph {} has no layer {}.", g.name, layer.saturating_add(1)))?;
        let (from, to) = match range {
            Some((a, b)) if a.is_finite() && b.is_finite() && a != b => (a.min(b), a.max(b)),
            Some(_) => return Err("The break needs two different finite values.".into()),
            None => {
                let built = build_scene(g, &self.project, &SceneOptions::default());
                let geo = built.layers.get(layer).ok_or("The layer is not drawn.")?;
                let m = if side.is_horizontal() { &geo.x } else { &geo.y };
                let at = |u: f64| m.from_pt(m.a + u * (m.b - m.a));
                let (a, b) = (at(0.45), at(0.55));
                let (a, b) = (round3(a, b - a), round3(b, b - a));
                if !(a.is_finite() && b.is_finite() && a != b) {
                    return Err("The axis has no range to break.".into());
                }
                (a.min(b), a.max(b))
            }
        };
        let n = l.axes.get(side).breaks.len();
        let seg = Axes::segment(side);
        self.activate_graph(graph);
        self.transact("Add axis break", None, |s| {
            let axis = s.project.graphs[graph].layers[layer].axes.get_mut(side);
            axis.breaks.push(AxisBreak::new(from, to, 50.0));
            s.selection = ObjectPath::parse(&format!("layer:{layer}/axes/{seg}/break:{n}"));
            Ok(format!(
                "Added a break leaving out {from} … {to} on the {} axis. Change range, position and marks in the inspector.",
                side.name().to_lowercase()
            ))
        })?;
        Ok(n)
    }

    /// Adds a tick-label table row to an axis showing `column` of workbook `book`. Without a
    /// book, the first plot's workbook is used; without a column, its first column that the
    /// plot does not use. Selects the new row and returns its index.
    pub fn add_tick_table_row(
        &mut self,
        graph: usize,
        layer: usize,
        side: AxisSide,
        book: Option<&str>,
        column: Option<&str>,
    ) -> OpResult<usize> {
        let g = self.graph(graph)?;
        let l = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("Graph {} has no layer {}.", g.name, layer.saturating_add(1)))?;
        let plot = l.plots.first();
        let book = match (book, plot) {
            (Some(b), _) => b.to_owned(),
            (None, Some(p)) => p.source.clone(),
            (None, None) => return Err("The layer has no plot; name a workbook.".into()),
        };
        let wb = self
            .project
            .workbooks
            .iter()
            .find(|w| w.name == book)
            .ok_or_else(|| format!("There is no workbook {book}."))?;
        let col = match column {
            Some(c) => wb
                .column(c)
                .ok_or_else(|| format!("{book} has no column {c}."))?,
            None => {
                let used = |c: &str| plot.is_some_and(|p| p.uses_column(&book, c));
                wb.columns
                    .iter()
                    .find(|c| !used(&c.meta.short_name))
                    .or(wb.columns.first())
                    .ok_or_else(|| format!("{book} has no columns."))?
            }
        };
        let short = col.meta.short_name.clone();
        let title = if col.meta.long_name.is_empty() {
            short.clone()
        } else {
            col.meta.long_name.clone()
        };
        let n = l.axes.get(side).labels.table.len();
        let seg = Axes::segment(side);
        self.activate_graph(graph);
        self.transact("Add tick-label row", None, |s| {
            let axis = s.project.graphs[graph].layers[layer].axes.get_mut(side);
            axis.labels
                .table
                .push(TickTableRow::new(&book, &short, &title));
            s.selection = ObjectPath::parse(&format!("layer:{layer}/axes/{seg}/labels/row:{n}"));
            Ok(format!(
                "Added a tick-label row with {book} column {short}. Pick another column in the inspector."
            ))
        })?;
        Ok(n)
    }

    /// Creates a double-Y graph of columns `ys` of workbook `book`: the first Y column on the
    /// left axis, every further one on its own right axis (side by side for more than one).
    /// Returns the graph index. A wrapper of [`Session::plot_selection`].
    pub fn plot_double_y(
        &mut self,
        book: usize,
        x: Option<usize>,
        ys: &[usize],
        kind: PlotKind,
    ) -> OpResult<usize> {
        self.plot_selection(
            &[crate::PlotSelection::with_x(book, x, ys)],
            &crate::PlotRequest::new(kind, crate::PlotTarget::NewDoubleY),
        )
        .map(|p| p.graph)
    }

    /// Brings every layer of graph `graph` back onto the page ([`layers_on_page`]) as one
    /// undo step ("Fit layers to page"). Changes nothing (and records no step) when all layers
    /// already lie on the page.
    pub fn fit_layers_to_page(&mut self, graph: usize) -> OpResult {
        let changes = layers_on_page(self.graph(graph)?);
        let mut layers: Vec<&ObjectPath> = changes.iter().map(|c| &c.0).collect();
        layers.dedup();
        let msg = match layers.len() {
            0 => "All layers already lie on the page.".to_owned(),
            1 => "Moved 1 layer back onto the page.".to_owned(),
            n => format!("Moved {n} layers back onto the page."),
        };
        if !changes.is_empty() {
            self.set_properties(graph, changes)?;
        }
        Ok(msg)
    }
}

/// Smallest width and height of a layer in percent of the page (also the smallest size a
/// layer can be dragged to on the canvas).
pub const MIN_LAYER_SIZE: f64 = 2.0;

/// The position changes that bring every layer of `graph` back onto the page: layers that
/// stick out of it, are smaller than [`MIN_LAYER_SIZE`] or have non-finite values (e.g. from a
/// script or an older file) are moved and shrunk to lie inside it. Layers that share another
/// layer's area (`link_area`) follow that one and are left alone.
pub fn layers_on_page(graph: &Graph) -> Vec<(ObjectPath, String, Value)> {
    let mut out = Vec::new();
    for (li, l) in graph.layers.iter().enumerate() {
        if Layer::linked(l.link_area, li).is_some() {
            continue;
        }
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };
        let w = finite(l.width, 80.0).clamp(MIN_LAYER_SIZE, 100.0);
        let h = finite(l.height, 80.0).clamp(MIN_LAYER_SIZE, 100.0);
        let left = finite(l.left, 10.0).clamp(0.0, 100.0 - w);
        let top = finite(l.top, 10.0).clamp(0.0, 100.0 - h);
        for (key, old, new) in [
            ("left", l.left, left),
            ("top", l.top, top),
            ("width", l.width, w),
            ("height", l.height, h),
        ] {
            if old.to_bits() != new.to_bits() {
                out.push((
                    ObjectPath::parse(&format!("layer:{li}")),
                    key.to_owned(),
                    Value::Float(new),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use novaplot_plot::YSide;

    #[test]
    fn layers_on_page_brings_off_page_and_tiny_layers_back() {
        let mut g = Graph::default();
        assert!(
            layers_on_page(&g).is_empty(),
            "the default layer lies on the page"
        );
        // Off the right edge (each value valid on its own), and tiny in the corner.
        (g.layers[0].left, g.layers[0].width) = (90.0, 50.0);
        let mut tiny = g.layers[0].clone();
        (tiny.left, tiny.top, tiny.width, tiny.height) = (100.0, 100.0, 0.0, f64::NAN);
        g.layers.push(tiny);
        for (path, key, value) in layers_on_page(&g) {
            path.set(&mut g, &key, value).unwrap();
        }
        for l in &g.layers {
            assert!(l.width >= MIN_LAYER_SIZE && l.height >= MIN_LAYER_SIZE);
            assert!(l.left >= 0.0 && l.left + l.width <= 100.0, "{l:?}");
            assert!(l.top >= 0.0 && l.top + l.height <= 100.0, "{l:?}");
        }
        assert_eq!((g.layers[0].left, g.layers[0].width), (50.0, 50.0));
        assert!(layers_on_page(&g).is_empty());
    }

    #[test]
    fn layers_on_page_fixes_layers_with_an_invalid_area_link() {
        // A link to itself or a later layer is ignored when drawing: the layer has its own area.
        let mut g = Graph::default();
        (g.layers[0].left, g.layers[0].width, g.layers[0].link_area) = (90.0, 50.0, 1);
        for (path, key, value) in layers_on_page(&g) {
            path.set(&mut g, &key, value).unwrap();
        }
        assert_eq!((g.layers[0].left, g.layers[0].width), (50.0, 50.0));
        assert!(layers_on_page(&g).is_empty());
    }

    #[test]
    fn fit_layers_to_page_is_one_undo_step() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        let steps = s.history.undo_len();
        assert_eq!(
            s.fit_layers_to_page(g).unwrap(),
            "All layers already lie on the page."
        );
        assert_eq!(s.history.undo_len(), steps, "no change, no step");
        (
            s.project.graphs[g].layers[0].left,
            s.project.graphs[g].layers[0].width,
        ) = (90.0, 50.0);
        assert_eq!(
            s.fit_layers_to_page(g).unwrap(),
            "Moved 1 layer back onto the page."
        );
        let l = &s.project.graphs[g].layers[0];
        assert_eq!((l.left, l.width), (50.0, 50.0));
        assert_eq!(s.history.undo_len(), steps + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[g].layers[0].left, 90.0);
        // As a model command on the active graph.
        s.execute("graph.fit_layers").unwrap();
        assert_eq!(s.project.graphs[g].layers[0].left, 50.0);
    }

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
        s
    }

    #[test]
    fn right_y_inset_and_panel_are_one_undo_step_each() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        let r = s.add_layer(g, NewLayer::RightY { host: 0 }).unwrap();
        assert_eq!(s.project.graphs[g].layers[r].y_side, YSide::Right);
        assert_eq!(s.selection.to_string(), format!("layer:{r}"));
        // Another right axis on the overlay goes to the shared area.
        let r2 = s.add_layer(g, NewLayer::RightY { host: r }).unwrap();
        assert_eq!(s.project.graphs[g].layers[r2].link_area, 1);
        s.add_layer(g, NewLayer::Inset { host: 0 }).unwrap();
        s.add_layer(g, NewLayer::PanelBelow).unwrap();
        assert_eq!(s.project.graphs[g].layers.len(), 5);
        for n in (1..5).rev() {
            s.execute("edit.undo").unwrap();
            assert_eq!(s.project.graphs[g].layers.len(), n);
        }
        assert!(s.add_layer(g, NewLayer::Inset { host: 7 }).is_err());
    }

    /// A double-Y graph has one plot per layer, one legend for both, and Y axes in the colours
    /// of their plots.
    #[test]
    fn double_y_graph_from_columns() {
        let mut s = Session::new(Project::demo());
        let ncols = s.project.workbooks[0].columns.len();
        assert!(ncols >= 3, "demo has {ncols} columns");
        let g = s
            .plot_double_y(0, Some(0), &[1, 2], PlotKind::Line)
            .unwrap();
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 2);
        assert_eq!(graph.layers[0].plots.len(), 1);
        assert_eq!(graph.layers[1].plots.len(), 1);
        assert_eq!(graph.legend_entries(0).len(), 2);
        let l = &graph.layers;
        assert!(l[0].axes.left.color_from_plot && l[1].axes.right.color_from_plot);
        assert!(!l[0].axes.bottom.color_from_plot);
        assert!(s.plot_double_y(0, Some(0), &[1], PlotKind::Line).is_err());
    }

    #[test]
    fn panel_grid_is_one_undo_step() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        s.arrange_panels(g, 2, 2, true, true).unwrap();
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 4);
        assert_eq!(graph.panels(), vec![0, 1, 2, 3]);
        assert!(
            graph.layers[1..]
                .iter()
                .all(|l| l.link_x == 1 && l.link_y == 1)
        );
        assert!(s.arrange_panels(g, 0, 2, true, true).is_err());
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[g].layers.len(), 1);
        // The layout commands.
        s.execute("graph.panels_3x1").unwrap();
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 3);
        assert!(graph.layers[0].top < graph.layers[1].top);
        assert!(!graph.layers[0].axes.bottom.labels.visible);
        assert!(graph.layers[2].axes.bottom.labels.visible);
    }

    #[test]
    fn panel_labels_are_regenerated_when_the_panels_are_arranged_again() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        let shapes = s.project.graphs[g].shapes.len();
        let msg = s
            .arrange_panels_labeled(g, 1, 2, false, true, Some(PanelLabels::ParenUpper))
            .unwrap();
        assert!(msg.contains("labelled (A), (B), (C)"), "{msg}");
        let texts = |s: &Session| -> Vec<String> {
            s.project.graphs[g]
                .shapes
                .iter()
                .filter(|a| novaplot_plot::panel_label_style(a).is_some())
                .map(|a| a.label.text.clone())
                .collect()
        };
        assert_eq!(texts(&s), ["(A)", "(B)"]);
        // The layout commands keep the style and number the new panels.
        s.execute("graph.panels_2x2").unwrap();
        assert_eq!(texts(&s), ["(A)", "(B)", "(C)", "(D)"]);
        s.stack_panels(g).unwrap();
        assert_eq!(texts(&s).len(), 4);
        s.arrange_panels_labeled(g, 2, 2, true, true, Some(PanelLabels::None))
            .unwrap();
        assert!(texts(&s).is_empty());
        assert_eq!(s.project.graphs[g].shapes.len(), shapes);
        // Labelling is part of the one undo step.
        s.execute("edit.undo").unwrap();
        assert_eq!(texts(&s).len(), 4);
    }

    #[test]
    fn axis_breaks_and_tick_rows() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        // Default: the middle 10 % of the drawn range.
        let i = s.add_axis_break(g, 0, AxisSide::Left, None).unwrap();
        let b = s.project.graphs[g].layers[0].axes.left.breaks[i].clone();
        assert!(b.from < b.to, "{b:?}");
        let geo =
            &build_scene(&s.project.graphs[g], &s.project, &SceneOptions::default()).layers[0];
        assert!(geo.y.lo < b.from && b.to < geo.y.hi);
        assert_eq!(s.selection.to_string(), "layer:0/axes/left/break:0");
        let i = s
            .add_axis_break(g, 0, AxisSide::Bottom, Some((5.0, 2.0)))
            .unwrap();
        let b = &s.project.graphs[g].layers[0].axes.bottom.breaks[i];
        assert_eq!((b.from, b.to), (2.0, 5.0));
        assert!(
            s.add_axis_break(g, 0, AxisSide::Bottom, Some((1.0, 1.0)))
                .is_err()
        );
        s.execute("edit.undo").unwrap();
        assert!(s.project.graphs[g].layers[0].axes.bottom.breaks.is_empty());

        // Tick-label row: by default an unplotted column of the plot's workbook.
        let i = s
            .add_tick_table_row(g, 0, AxisSide::Bottom, None, None)
            .unwrap();
        let row = s.project.graphs[g].layers[0].axes.bottom.labels.table[i].clone();
        let p = &s.project.graphs[g].layers[0].plots[0];
        assert_eq!(row.book, p.source);
        assert!(row.column != p.x_column && row.column != p.y_column);
        assert!(
            s.add_tick_table_row(g, 0, AxisSide::Bottom, None, Some("nope"))
                .is_err()
        );
        // The commands work on the selected axis.
        s.selection = ObjectPath::parse("layer:0/axes/bottom/labels");
        assert_eq!(s.selected_axis(), Some((g, 0, AxisSide::Bottom)));
        s.execute("axis.add_tick_row").unwrap();
        s.selection = ObjectPath::parse("layer:0/axes/left");
        s.execute("axis.add_break").unwrap();
        let axes = &s.project.graphs[g].layers[0].axes;
        assert_eq!(
            (axes.bottom.labels.table.len(), axes.left.breaks.len()),
            (2, 2)
        );
        s.selection = ObjectPath::parse("layer:0");
        assert!(s.execute("axis.add_break").is_err());
        assert_eq!(parse_side("Y"), Ok(AxisSide::Left));
        assert!(parse_side("z").is_err());
    }

    #[test]
    fn default_break_on_a_narrow_range_far_from_zero() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        let axis = &mut s.project.graphs[g].layers[0].axes.bottom;
        (axis.min, axis.max) = (Some(1000.0), Some(1000.1));
        let i = s.add_axis_break(g, 0, AxisSide::Bottom, None).unwrap();
        let b = &s.project.graphs[g].layers[0].axes.bottom.breaks[i];
        assert!(1000.0 < b.from && b.from < b.to && b.to < 1000.1, "{b:?}");
        assert!((b.from - 1000.045).abs() < 1e-9 && (b.to - 1000.055).abs() < 1e-9);
    }

    #[test]
    fn deleting_and_moving_layers_keeps_links_valid() {
        let mut s = session();
        let g = s.active_graph.unwrap();
        s.add_layer(g, NewLayer::RightY { host: 0 }).unwrap();
        s.add_layer(g, NewLayer::PanelBelow).unwrap();
        // Moving the overlay before its host clears its links.
        s.move_layer(g, 1, 0).unwrap();
        let l = &s.project.graphs[g].layers;
        assert_eq!((l[0].link_area, l[0].link_x), (0, 0));
        assert_eq!(l[2].link_x, 2, "panel still follows the old first layer");
        s.execute("edit.undo").unwrap();
        // Deleting the host leaves the overlay where the host was.
        let host = s.project.graphs[g].layers[0].clone();
        s.selection = ObjectPath::parse("layer:0");
        s.execute("edit.delete").unwrap();
        let l = &s.project.graphs[g].layers;
        assert_eq!(l[0].link_area, 0);
        assert_eq!((l[0].left, l[0].width), (host.left, host.width));
    }
}
