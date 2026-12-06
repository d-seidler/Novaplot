//! The operation pane in the window (F-8): opening it on a column, a curve or a recorded
//! result, and running what it asks for. The pane itself is `crate::op_host`.

use super::*;
use crate::cursor::CursorMode;
use crate::op_host::PaneEvent;
use crate::results_panel::{LastResult, ResultsEvent};

impl NovaplotApp {
    pub(super) fn background_analysis(&self, op: &str, options: &serde_json::Value) -> bool {
        self.background_jobs
            && (matches!(op, "fit" | "signal.cwt" | "timeseries.arima")
                || (op == "grid.xyz" && options["method"] == "kriging"))
    }

    /// Opens the pane for operation `op`: on the curve selected in the graph in front (its
    /// sheet, Y column and X column), else on the first selected column of the active sheet.
    pub(super) fn open_op_pane(&mut self, op: &str) -> Result<(), String> {
        if matches!(op, "grid.xyz" | "xrd.pole_correct") {
            let (sheet, mut columns) = self.xyz_inputs()?;
            let mut angle_unit = None;
            if op == "xrd.pole_correct" {
                // XYZ of a pole map is φ, χ, intensity. Insert the corrected column beside I.
                angle_unit = self
                    .curve_in_front()
                    .and_then(|(g, l, p)| {
                        let layer = &self.session.project.graphs[g].layers[l];
                        (layer.plots[p].kind == novaplot_plot::PlotKind::PolarMap)
                            .then_some(layer.polar.angle.unit == novaplot_plot::AngleUnit::Radians)
                    })
                    .or_else(|| {
                        match self.session.project.workbooks[sheet]
                            .column(&columns[0])?
                            .meta
                            .units
                            .trim()
                        {
                            "rad" | "radians" => Some(true),
                            "°" | "deg" | "degrees" => Some(false),
                            _ => None,
                        }
                    });
                columns.reverse();
            }
            let id = self.session.project.workbooks[sheet].doc.id;
            self.op_pane.open(&self.session, op, id, columns, None)?;
            if let Some(radians) = angle_unit {
                self.op_pane.options["phi_radians"] = radians.into();
            }
            return Ok(());
        }
        // On a curve (QOL-07): its columns, the cursor range or the visible X range of its
        // layer, and its layer for the result.
        if let Some((g, l, p)) = self.curve_in_front() {
            let range = self.cursor_range(g, l, p);
            if let Ok(inputs) = self.session.curve_inputs(g, l, p, range) {
                self.op_pane
                    .open(&self.session, op, inputs.sheet, inputs.columns, inputs.x)?;
                self.op_pane.range = inputs.range;
                self.op_pane.layer = Some((self.session.project.graphs[g].doc.id, l));
                self.op_pane.add_to_graph = true;
                return Ok(());
            }
        }
        let b = self.require_book()?;
        let wb = &self.session.project.workbooks[b];
        let col = self.selected_columns(b).first().copied().unwrap_or(1);
        let col = col.min(wb.columns.len().saturating_sub(1));
        let name = wb
            .columns
            .get(col)
            .map(|c| c.meta.short_name.clone())
            .ok_or("The sheet has no column.")?;
        let id = wb.doc.id;
        self.op_pane.open(&self.session, op, id, vec![name], None)
    }

    /// The curve selected in the graph in front: (graph, layer, plot).
    pub(super) fn curve_in_front(&self) -> Option<(usize, usize, usize)> {
        (self.front().kind == FrontKind::Graph)
            .then(|| self.session.selected_plot())
            .flatten()
    }

    /// The X range between the data cursors A and B of graph `g` when they are shown and
    /// both sit on plot `p` of layer `l`.
    fn cursor_range(&self, g: usize, l: usize, p: usize) -> Option<[f64; 2]> {
        let view = self.view(g)?;
        if view.cursor.mode != CursorMode::Cursors {
            return None;
        }
        let graph = self.session.project.graphs.get(g)?;
        let curves = crate::cursor::curves(graph, &self.session.project);
        let x = |c: &crate::cursor::Cursor| {
            let curve = curves
                .iter()
                .find(|k| k.layer == c.layer && k.plot == c.plot)?;
            (c.layer == l && c.plot == p).then_some(())?;
            curve.at(c.index, c.t).map(|(x, _)| x)
        };
        let [Some(a), Some(b)] = &view.cursor.cursors else {
            return None;
        };
        let (a, b) = (x(a)?, x(b)?);
        Some([a.min(b), a.max(b)])
    }

    /// The results panel beside the document, while it is open.
    pub(super) fn results_panel_ui(&mut self, ui: &mut Ui) {
        if !self.results.open {
            return;
        }
        let shown = egui::Panel::right(self.part_id("results_panel"))
            .resizable(true)
            .default_size(320.0)
            .size_range(240.0..=640.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .show(ui, |ui| self.results.show(ui, &self.session))
                    .inner
            });
        match shown.inner {
            Some(ResultsEvent::OpenSheet(i)) => self.open(Tab::Workbook(i)),
            Some(ResultsEvent::Copied(name)) => self.info(format!("Copied {name} as a table.")),
            None => {}
        }
    }

    /// The sheet and X, Y, Z columns (short names) for gridding: those of the contour, heatmap
    /// or image plot selected in the graph in front; else the first three selected columns of
    /// the active sheet, without such a selection its X- and Z-designated columns and the
    /// first other column as Y.
    fn xyz_inputs(&self) -> Result<(usize, Vec<String>), String> {
        let s = &self.session;
        let from_plot = (self.front().kind == FrontKind::Graph)
            .then(|| s.selected_plot())
            .flatten()
            .and_then(|(g, l, p)| {
                let plot = s.project.graphs.get(g)?.layers.get(l)?.plots.get(p)?;
                let sheet = s.project.source_index(&plot.source)?;
                (!plot.z_column.is_empty() && plot.x_sheet() == plot.source).then(|| {
                    let cols = [&plot.x_column, &plot.y_column, &plot.z_column];
                    (sheet, cols.map(String::clone).to_vec())
                })
            });
        if let Some(found) = from_plot {
            return Ok(found);
        }
        let b = self.require_book()?;
        let wb = &s.project.workbooks[b];
        let n = wb.columns.len();
        if n == 0 {
            return Err("The sheet has no column.".into());
        }
        let selected = self.selected_columns(b);
        let cols = if selected.len() >= 3 {
            [selected[0], selected[1], selected[2]]
        } else {
            use novaplot_data::ColumnRole;
            let role = |r: ColumnRole| wb.columns.iter().position(|c| c.meta.role == r);
            let x = role(ColumnRole::X).unwrap_or(0);
            let z = role(ColumnRole::Z).unwrap_or(n - 1);
            let y = (0..n).find(|&c| c != x && c != z).unwrap_or(0);
            [x, y, z]
        };
        let names = cols.map(|c| wb.columns[c.min(n - 1)].meta.short_name.clone());
        Ok((b, names.to_vec()))
    }

    /// "Change parameters…": opens the pane on the result in the first selected column of the
    /// active sheet.
    pub(super) fn change_parameters(&mut self) -> Result<(), String> {
        let b = self.require_book()?;
        let col = self
            .selected_columns(b)
            .first()
            .copied()
            .ok_or("Select a column that holds the result of an analysis.")?;
        let record = self.session.record_of_column(b, col).ok_or_else(|| {
            format!(
                "Column {} is not the result of an analysis that Novaplot recorded (smoothing, filters, calculus, peaks, fits, statistical tests, time series, gridding, reshaping).",
                col + 1
            )
        })?;
        self.change_parameters_of(record)
    }

    /// The pane at the side of the document, while it is open.
    pub(super) fn op_pane_ui(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if !self.op_pane.open {
            return;
        }
        self.op_pane
            .folder
            .clone_from(&self.windows[self.win].current_folder);
        egui::Panel::right(self.part_id("op_pane"))
            .resizable(true)
            .default_size(330.0)
            .size_range(260.0..=560.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.op_pane.show(ui, &mut self.session) == Some(PaneEvent::Run) {
                        actions.push(Action::RunOpPane);
                    }
                });
            });
    }

    /// Runs what the pane shows: the operation anew, or its record with the new options.
    /// On success the pane closes and the result is selected in its sheet; on failure the
    /// error stays in the pane.
    pub(super) fn run_op_pane(&mut self) {
        if self.op_pane.op == "reshape"
            && self.op_pane.record.is_none()
            && self.run_reshape_replace()
        {
            return;
        }
        let pane = &self.op_pane;
        if self.background_analysis(&pane.op, &pane.options) {
            let (send, receive) = std::sync::mpsc::channel();
            let title = novaplot_session::operations::operation(&pane.op)
                .expect("open operation")
                .label();
            let job = self.session.spawn_analysis(
                &pane.op,
                pane.inputs(),
                pane.options.clone(),
                pane.record,
                move |s, out| {
                    let _ = send.send(LastResult::from_outcome(s, title, out));
                },
            );
            match job {
                Ok(id) => {
                    for j in self.session.jobs.running() {
                        if matches!(j.kind, novaplot_session::jobs::JobKind::Preview(owner) if owner == crate::op_host::PREVIEW_OWNER)
                        {
                            j.progress.cancel();
                        }
                    }
                    self.analysis_runs
                        .insert(id, (std::mem::take(&mut self.op_pane), receive));
                }
                Err(e) => {
                    self.op_pane.error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            }
            return;
        }
        // A new statistics result also gets the graphs of its analysis.
        if self.op_pane.record.is_none() && crate::op_forms::stats::is_analysis(&self.op_pane.op) {
            self.run_stats_pane();
            return;
        }
        let pane = &self.op_pane;
        let (op, options) = (pane.op.clone(), pane.options.clone());
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        // "Add result to this graph": the layer of the curve the pane was opened on.
        let into = pane
            .layer
            .filter(|_| pane.add_to_graph && pane.record.is_none())
            .and_then(|(id, l)| Some((self.session.project.graph_pos(id)?, l)));
        let result = match (pane.record, into) {
            (Some(r), _) => self.session.rerun_with(r, options.clone()),
            (None, Some((g, l))) => {
                self.session
                    .run_operation_into_layer(&op, pane.inputs(), options.clone(), g, l)
            }
            (None, None) => self
                .session
                .run_operation(&op, pane.inputs(), options.clone()),
        };
        match result {
            Ok(out) => {
                self.session.prefs.set_last_options(&op, options);
                self.op_pane.open = false;
                let title =
                    novaplot_session::operations::operation(&op).map_or(op.as_str(), |o| o.label());
                self.results
                    .set(LastResult::from_outcome(&self.session, title, &out));
                if let Some((g, _)) = into.filter(|_| self.session.project.graphs.len() == g0) {
                    // The result is in the graph (or the results panel): the graph stays in front.
                    self.sync_tabs(g0, b0);
                    self.open(Tab::Graph(g));
                    match out.warnings.first() {
                        Some(w) => self.warn(format!("{} {w}", out.message)),
                        None => self.info(out.message),
                    }
                    return;
                }
                let rows = self.session.project.workbooks[out.sheet].rows();
                if let (Some(&first), Some(&last)) = (out.columns.first(), out.columns.last()) {
                    self.grids
                        .entry(out.sheet)
                        .or_default()
                        .select_block(first..last + 1, 0..rows);
                }
                // A new graph (gridding with a plot) comes to the front, else a result sheet.
                self.sync_tabs(g0, b0);
                if self.session.project.graphs.len() == g0 {
                    let sheet = match (out.columns.is_empty(), out.sheets.first()) {
                        (true, Some(&s)) => s,
                        _ => out.sheet,
                    };
                    self.open(Tab::Workbook(sheet));
                }
                match out.warnings.first() {
                    Some(w) => self.warn(format!("{} {w}", out.message)),
                    None => self.info(out.message),
                }
            }
            Err(e) => {
                self.op_pane.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
    }
}
