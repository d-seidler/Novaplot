//! Analyses run on a curve of a graph (QOL-07): the inputs of an operation from the curve (its
//! sheet, Y and X columns and the visible X range of its layer), the X range as an input
//! ([`Inputs::range`]: the rows outside it are masked in a copy of the input sheet), and
//! drawing the result into the curve's layer in the same undo step.

use novaplot_plot::{PlotKind, SceneOptions, build_scene};

use super::{Inputs, OpOutcome};
use crate::stats_ops::x_column;
use crate::{OpResult, PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook};

impl Inputs {
    /// X coordinates for the first input column, in worksheet row order. Explicit X takes
    /// precedence over the column's associated X or row numbers. X outside the input range
    /// is returned as NaN so a preview can omit those points without shifting the rows.
    pub fn x_values(&self, p: &Project) -> OpResult<Vec<f64>> {
        let (wb, cols, x) = self.resolve(p)?;
        Ok(column_x_values(wb, cols[0], x, self.range))
    }

    /// A copy of `p` whose input columns are masked in the rows whose X lies outside
    /// [`Inputs::range`] (X: the X column of the inputs, else the nearest X column to the left
    /// of each data column, else the row number); `None` when no range is set.
    pub(crate) fn restricted(&self, p: &Project) -> OpResult<Option<Project>> {
        let Some([lo, hi]) = self.range else {
            return Ok(None);
        };
        // NaN ends count as empty too.
        if lo.partial_cmp(&hi).is_none_or(|o| o.is_gt()) {
            return Err(format!(
                "The X range {lo} … {hi} is empty: its start must not be greater than its end."
            ));
        }
        let (_, cols, x) = self.resolve(p)?;
        let sheet = p.sheet_pos(self.sheet).expect("resolved above");
        let mut copy = p.clone();
        let wb = &mut copy.workbooks[sheet];
        for c in cols {
            let xs = column_x_values(wb, c, x, self.range);
            let column = &mut wb.columns[c];
            let n = column.len();
            let outside = |r: usize| xs.get(r).is_none_or(|v| v.is_nan());
            // Mask runs of rows at once.
            let mut r = 0;
            while r < n {
                if !outside(r) {
                    r += 1;
                    continue;
                }
                let start = r;
                while r < n && outside(r) {
                    r += 1;
                }
                column.set_masked_range(start..r, true);
            }
        }
        Ok(Some(copy))
    }
}

/// X coordinates of a data column, with any coordinates outside `range` set to NaN.
fn column_x_values(
    wb: &Workbook,
    column: usize,
    x: Option<usize>,
    range: Option<[f64; 2]>,
) -> Vec<f64> {
    let mut xs = match x.or_else(|| x_column(wb, column)) {
        Some(x) => wb.columns[x].analysis_values(),
        None => (1..=wb.columns[column].len())
            .map(|row| row as f64)
            .collect(),
    };
    if let Some([lo, hi]) = range {
        for x in &mut xs {
            if !(lo..=hi).contains(x) {
                *x = f64::NAN;
            }
        }
    }
    xs
}

impl Session {
    /// The inputs of an analysis of plot `plot` in layer `layer` of graph `graph`: its sheet,
    /// its Y column and its X column (if it comes from the same sheet), and the X range
    /// `range`, else the visible X range of the layer. The range is left out when it holds
    /// all points of the curve.
    pub fn curve_inputs(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        range: Option<[f64; 2]>,
    ) -> OpResult<Inputs> {
        let g = self.graph(graph)?;
        let p = g
            .layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| {
                format!(
                    "Graph {} has no plot {} in layer {}.",
                    g.name,
                    plot + 1,
                    layer + 1
                )
            })?;
        let sheet = self
            .project
            .source_index(&p.source)
            .ok_or_else(|| format!("The plot's data ({}) are not in a worksheet.", p.source))?;
        let wb = &self.project.workbooks[sheet];
        let x = (p.x_sheet() == p.source && !p.x_column.is_empty()).then(|| p.x_column.clone());
        let mut inputs = Inputs {
            sheet: wb.doc.id,
            columns: vec![p.y_column.clone()],
            x,
            range: None,
        };
        let (_, cols, xi) = inputs.resolve(&self.project)?;
        let [lo, hi] = match range {
            Some(r) => r,
            None => {
                let scene = build_scene(g, &self.project, &SceneOptions::default());
                let Some(geo) = scene.layers.get(layer) else {
                    return Ok(inputs);
                };
                [geo.x.lo.min(geo.x.hi), geo.x.lo.max(geo.x.hi)]
            }
        };
        let ys = wb.columns[cols[0]].analysis_values();
        let xs = column_x_values(wb, cols[0], xi, None);
        let all_inside = xs
            .iter()
            .zip(&ys)
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .all(|(&x, _)| x >= lo && x <= hi);
        if !all_inside {
            inputs.range = Some([lo, hi]);
        }
        Ok(inputs)
    }

    /// Runs operation `op` (see [`Session::run_operation`]) and draws its first new column
    /// as a line into layer `layer` of graph `graph`, against the X of the inputs, unless the
    /// operation drew it there itself. A column whose unit differs from the unit of the
    /// layer's Y data (neither empty) goes onto a new right Y axis on the layer's area
    /// (double-Y). One undo step with the result.
    pub fn run_operation_into_layer(
        &mut self,
        op: &str,
        inputs: Inputs,
        options: serde_json::Value,
        graph: usize,
        layer: usize,
    ) -> OpResult<OpOutcome> {
        let id = self.graph(graph)?.doc.id;
        if self.project.graphs[graph].layers.get(layer).is_none() {
            return Err(format!(
                "Graph {} has no layer {}.",
                self.project.graphs[graph].name,
                layer + 1
            ));
        }
        let label = super::operation(op)?.undo_label(&options);
        self.group(&label, |s| {
            let out = s.run_operation(op, inputs.clone(), options)?;
            let Some(&first) = out.columns.first() else {
                return Ok(out);
            };
            let graph = s
                .project
                .graph_pos(id)
                .ok_or("The graph of the curve is gone.")?;
            let wb = &s.project.workbooks[out.sheet];
            let names: Vec<&str> = out
                .columns
                .iter()
                .map(|&c| wb.columns[c].meta.short_name.as_str())
                .collect();
            let shown = s.project.graphs[graph].layers[layer]
                .plots
                .iter()
                .any(|p| p.source == wb.name && names.contains(&p.y_column.as_str()));
            if !shown {
                let x = inputs
                    .x
                    .as_deref()
                    .and_then(|x| wb.columns.iter().position(|c| c.meta.short_name == x));
                let sel = PlotSelection::with_x(out.sheet, x, &[first]);
                // A result in another unit (a derivative, an integral) would dwarf the data on
                // its axis: it gets a right Y axis of its own, titled from its long name and unit.
                let unit = &wb.columns[first].meta.units;
                let target = match s.layer_y_unit(graph, layer) {
                    Some(data) if !unit.is_empty() && !data.is_empty() && *unit != data => {
                        PlotTarget::NewRightY { graph, host: layer }
                    }
                    _ => PlotTarget::Layer { graph, layer },
                };
                let placed = s.plot_selection(&[sel], &PlotRequest::new(PlotKind::Line, target))?;
                // Named after the result, so the object tree says what it is (the name follows
                // the column's long name, see `Plot::generated_name`).
                let name = s.project.workbooks[out.sheet].columns[first]
                    .meta
                    .long_name
                    .clone();
                if let Some(&(li, pi)) = placed.plots.first()
                    && !name.is_empty()
                {
                    let plot = &mut s.project.graphs[graph].layers[li].plots[pi];
                    plot.name = name;
                    plot.follow_data = Some(true);
                }
            }
            Ok(out)
        })
    }

    /// The unit of the Y column of the first plot of layer `layer` of graph `graph`, if it
    /// comes from a worksheet.
    fn layer_y_unit(&self, graph: usize, layer: usize) -> Option<String> {
        let p = self.project.graphs[graph].layers[layer].plots.first()?;
        let wb = &self.project.workbooks[self.project.source_index(&p.source)?];
        Some(wb.column(&p.y_column)?.meta.units.clone())
    }
}
