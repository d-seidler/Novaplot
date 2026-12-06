//! Drawn annotations of a graph (`Graph::shapes`, paths `shape:N`): add, delete, duplicate,
//! move, label a data point (callout) and measure between two data points (dimension line).
//! Each operation is one undo step; moves with the same merge key form one step (drags).

use novaplot_core::props::ObjectPath;
use novaplot_plot::scene::DataSource;
use novaplot_plot::{Annotation, LayerGeometry, SceneOptions, build_scene};

use crate::{OpResult, Session};

/// Default distance of a callout text from its point in points (right, up).
pub const CALLOUT_OFFSET: (f64, f64) = (30.0, -24.0);

/// The part of an annotation a move acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationPart {
    /// The whole annotation (both points).
    Whole,
    /// Only the start point (the pointed-at point of a callout).
    Start,
    /// Only the end point (the text of a callout).
    End,
}

/// Path of annotation `i`: `shape:i`.
pub fn annotation_path(i: usize) -> ObjectPath {
    ObjectPath::root().child(format!("shape:{i}"))
}

impl Session {
    fn check_annotation(&self, graph: usize, index: usize) -> OpResult<()> {
        let n = self.graph(graph)?.shapes.len();
        if index >= n {
            return Err(format!(
                "There is no annotation {index} (the graph has {n})."
            ));
        }
        Ok(())
    }

    /// Adds `annotation` to graph `graph` as one undo step and selects it. Returns its index.
    pub fn add_annotation(&mut self, graph: usize, annotation: Annotation) -> OpResult<usize> {
        self.check_points(graph, &annotation)?;
        let label = format!("Add {}", annotation.kind.label().to_lowercase());
        self.activate_graph(graph);
        self.transact(&label, None, |s| {
            let shapes = &mut s.project.graphs[graph].shapes;
            shapes.push(annotation);
            let i = shapes.len() - 1;
            s.selection = annotation_path(i);
            Ok(i)
        })
    }

    /// Deletes annotation `index` of graph `graph` as one undo step.
    pub fn delete_annotation(&mut self, graph: usize, index: usize) -> OpResult {
        self.check_annotation(graph, index)?;
        self.transact("Delete annotation", None, |s| {
            let a = s.project.graphs[graph].shapes.remove(index);
            if s.selection
                .0
                .first()
                .is_some_and(|p| p.starts_with("shape:"))
            {
                s.selection = ObjectPath::root();
            }
            Ok(format!("Deleted {}.", a.kind.label().to_lowercase()))
        })
    }

    /// Duplicates annotation `index` of graph `graph`, shifted by 8 pt to the right and down,
    /// as one undo step, and selects the copy. Returns its index.
    pub fn duplicate_annotation(&mut self, graph: usize, index: usize) -> OpResult<usize> {
        self.duplicate_annotation_from(graph, index, None)
    }

    /// Duplicates a shape at its current page-space distance from an earlier copy.
    pub(crate) fn duplicate_annotation_from(
        &mut self,
        graph: usize,
        index: usize,
        previous: Option<usize>,
    ) -> OpResult<usize> {
        self.check_annotation(graph, index)?;
        let mut copy = self.project.graphs[graph].shapes[index].clone();
        let layers = self.annotation_geometry(graph, &copy, None);
        let size = self.page_size(graph)?;
        let rect = novaplot_render::kurbo::Rect::new(0.0, 0.0, size.0, size.1);
        let (dx, dy) = previous
            .and_then(|i| {
                let start = |a: &Annotation| {
                    novaplot_plot::scene::resolve_point(&a.start, rect, &layers, None)
                };
                let delta = start(&copy)? - start(self.project.graphs[graph].shapes.get(i)?)?;
                Some((delta.x, delta.y))
            })
            .unwrap_or((8.0, 8.0));
        copy.translate(dx, dy, size, &layers);
        self.activate_graph(graph);
        self.transact("Duplicate annotation", None, |s| {
            let shapes = &mut s.project.graphs[graph].shapes;
            shapes.push(copy);
            let i = shapes.len() - 1;
            s.selection = annotation_path(i);
            Ok(i)
        })
    }

    /// Moves `part` of annotation `index` by `dx`, `dy` points on the page (y down). Data
    /// points stay in data coordinates (converted through the axes), page and layer-area
    /// points in theirs. `geometry` is the layer geometry of the drawn graph
    /// (`BuiltScene::layers`, e.g. from the view); `None` lays the graph out. Moves with the
    /// same `merge` key in quick succession form one undo step (a drag).
    pub fn move_annotation(
        &mut self,
        graph: usize,
        index: usize,
        part: AnnotationPart,
        (dx, dy): (f64, f64),
        geometry: Option<&[LayerGeometry]>,
        merge: Option<&str>,
    ) -> OpResult<()> {
        self.check_annotation(graph, index)?;
        if !(dx.is_finite() && dy.is_finite()) {
            return Err("The shift must be finite.".into());
        }
        let page = self.page_size(graph)?;
        let mut a = self.project.graphs[graph].shapes[index].clone();
        let layers = self.annotation_geometry(graph, &a, geometry);
        match part {
            AnnotationPart::Whole => a.translate(dx, dy, page, &layers),
            AnnotationPart::Start => a.move_point(false, dx, dy, page, &layers),
            AnnotationPart::End => a.move_point(true, dx, dy, page, &layers),
        }
        let before = self.revision();
        let name = crate::object_names::ObjectNames::new(self.graph(graph)?, &self.project)
            .label(&annotation_path(index));
        self.transact(&format!("Move {name}"), merge, |s| {
            s.project.graphs[graph].shapes[index] = a;
            Ok(())
        })?;
        if part == AnnotationPart::Whole {
            self.follow_copy_move(graph, &annotation_path(index), before);
        }
        Ok(())
    }

    /// Replaces annotation `index` of graph `graph` with `annotation` (e.g. the result of a
    /// drag that moved or reshaped it, or snapped a point onto data). Replacements with the
    /// same `merge` key in quick succession form one undo step.
    pub fn replace_annotation(
        &mut self,
        graph: usize,
        index: usize,
        annotation: Annotation,
        merge: Option<&str>,
    ) -> OpResult<()> {
        self.check_annotation(graph, index)?;
        self.check_points(graph, &annotation)?;
        if self.project.graphs[graph].shapes[index] == annotation {
            return Ok(());
        }
        let name = crate::object_names::ObjectNames::new(self.graph(graph)?, &self.project)
            .label(&annotation_path(index));
        let label = format!("Edit {name}");
        let before = self.revision();
        self.transact(&label, merge, |s| {
            s.project.graphs[graph].shapes[index] = annotation;
            Ok(())
        })?;
        if merge.is_some_and(|m| m.starts_with("move:") || m.starts_with("nudge:")) {
            self.follow_copy_move(graph, &annotation_path(index), before);
        }
        Ok(())
    }

    /// Checks that the points of `a` have finite coordinates and refer to existing layers.
    fn check_points(&self, graph: usize, a: &Annotation) -> OpResult<()> {
        let g = self.graph(graph)?;
        for p in [&a.start, &a.end] {
            if p.coords.uses_layer() && p.layer_index().is_none() {
                return Err(format!(
                    "Layer {} does not exist: layers are numbered from 1.",
                    p.layer
                ));
            }
            if let Some(l) = p.layer_index()
                && l >= g.layers.len()
            {
                return Err(format!(
                    "Layer {} does not exist (the graph has {}).",
                    l + 1,
                    g.layers.len()
                ));
            }
            if !(p.x.is_finite() && p.y.is_finite()) {
                return Err("Annotation points need finite coordinates.".into());
            }
        }
        Ok(())
    }

    /// Labels row `row` of plot `plot` in layer `layer` with a callout that follows the data
    /// point when the axes change, as one undo step, and selects it. `text` defaults to
    /// `x = {x}, y = {y}`: the point's values, formatted like the tick labels. Returns the
    /// annotation index.
    pub fn annotate_point(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        row: usize,
        text: Option<&str>,
    ) -> OpResult<usize> {
        let (x, y) = self.point_value(graph, layer, plot, row)?;
        let text = text.unwrap_or("x = {x}, y = {y}");
        let (dx, dy) = CALLOUT_OFFSET;
        self.add_annotation(graph, Annotation::callout(layer, x, y, text, dx, dy))
    }

    /// Adds a dimension line between data points `a` and `b` (x, y in data units) of layer
    /// `layer`, labelled with Δx and Δy formatted like the tick labels, as one undo step, and
    /// selects it. Returns the annotation index.
    pub fn add_dimension(
        &mut self,
        graph: usize,
        layer: usize,
        a: (f64, f64),
        b: (f64, f64),
    ) -> OpResult<usize> {
        if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
            return Err("A dimension line needs two points with finite coordinates.".into());
        }
        self.add_annotation(graph, Annotation::dimension(layer, a, b))
    }

    /// The data point (x, y) in row `row` of plot `plot` in layer `layer`.
    pub fn point_value(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        row: usize,
    ) -> OpResult<(f64, f64)> {
        let g = self.graph(graph)?;
        let l = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("Layer {} does not exist.", layer.saturating_add(1)))?;
        let p = l
            .plots
            .get(plot)
            .ok_or_else(|| format!("Layer {} has no plot {plot}.", layer + 1))?;
        let col = |sheet: &str, c: &str| {
            self.project
                .values(sheet, c)
                .ok_or_else(|| format!("Workbook {sheet} has no column '{c}'."))
        };
        let (xs, ys) = (col(p.x_sheet(), &p.x_column)?, col(&p.source, &p.y_column)?);
        let n = xs.len().min(ys.len());
        if row >= n {
            return Err(format!("Row {row} does not exist (the plot has {n} rows)."));
        }
        let (x, y) = (xs[row], ys[row]);
        if !(x.is_finite() && y.is_finite()) {
            return Err(format!("Row {row} has no numeric data point."));
        }
        Ok((x, y))
    }

    /// Page size of graph `graph` in points.
    fn page_size(&self, graph: usize) -> OpResult<(f64, f64)> {
        let page = &self.graph(graph)?.page;
        Ok((page.width_pt(), page.height_pt()))
    }

    /// Layer geometry for moving `a`: `given`, or the laid-out graph when a point is bound to
    /// a layer (empty otherwise).
    fn annotation_geometry(
        &self,
        graph: usize,
        a: &Annotation,
        given: Option<&[LayerGeometry]>,
    ) -> Vec<LayerGeometry> {
        if let Some(g) = given {
            return g.to_vec();
        }
        if a.home_layer().is_none() {
            return Vec::new();
        }
        build_scene(
            &self.project.graphs[graph],
            &self.project,
            &SceneOptions::default(),
        )
        .layers
    }
}

/// A short description of an annotation for overviews, e.g.
/// `callout from data of layer 1 to offset`.
pub fn describe(a: &Annotation) -> String {
    let coords = |p: &novaplot_plot::AnchorPoint| match p.layer_index() {
        Some(l) => format!("{} of layer {}", p.coords.key(), l + 1),
        None => p.coords.key().to_owned(),
    };
    format!(
        "{} from {} to {}",
        a.kind.key(),
        coords(&a.start),
        coords(&a.end)
    )
}
