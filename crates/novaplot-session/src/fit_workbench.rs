//! The fit workbench (F-7): the state of fitting one curve, kept in the session (not in the
//! window), so the window, MCP and tests share it. It holds the curve, the current request
//! (model, start values, weights, X range) and a table of fits tried on it; trying a model
//! changes nothing in the project, keeping one adds its report, curve sheet and curve plot as
//! one undo step.
//!
//! Trying runs [`Session::fit_try`] directly ([`Session::workbench_try`]) or as a preview job
//! ([`Session::workbench_try_in_background`], F-3), whose result becomes a row when it
//! arrives.

use novaplot_analysis::fit::nonparametric::{NonparametricKind, default_smoothing};
use novaplot_analysis::library::{by_id, functions};
use novaplot_core::DocId;
use novaplot_plot::{SceneOptions, build_scene};

use crate::fitting::fmt;
use crate::jobs::{Apply, JobId, JobKind};
use crate::user_functions::{USER_PREFIX, user_function_id};
use crate::{FitOutcome, FitRequest, FitTrial, OpResult, Project, Session};

/// The curve the workbench fits: a plot, by graph id, layer and plot index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FitTarget {
    /// The graph.
    pub graph: DocId,
    /// Layer index.
    pub layer: usize,
    /// Plot index in the layer.
    pub plot: usize,
}

/// The state of the fit workbench.
#[derive(Debug, Clone, PartialEq)]
pub struct FitWorkbench {
    pub(crate) edit_id: u64,
    /// Last error displayed in the tab.
    pub error: Option<String>,
    /// Kind of fit shown in the tab.
    pub mode: crate::FitMode,
    /// Settings of the global, surface or ODR panel.
    pub options: crate::operations::FitOptions,
    /// X error column for orthogonal distance regression; empty uses the plot assignment.
    pub x_error: String,
    /// Global and surface previews, in try order. Each owns its inputs and options.
    pub mode_rows: Vec<ModeTrial>,
    /// Global or surface preview selected in the table.
    pub mode_row: Option<usize>,
    /// The curve.
    pub target: FitTarget,
    /// What the next try fits (model, start values, weights, X range).
    pub request: FitRequest,
    /// The fits tried, in the order they were made.
    pub rows: Vec<FitTrial>,
    /// The row shown in detail (parameters, curve), if any.
    pub current: Option<usize>,
    // QOL-01 inputs: data and model panels, auto fit.
    /// Number of points the request fits, or why it cannot be fitted (as of the last change
    /// of the request).
    pub points: OpResult<usize>,
    /// Every change of the request starts a try in the background.
    pub auto_fit: bool,
    /// The try running in the background, if any.
    pub running: Option<JobId>,
    /// Rows ticked "show in the curve panel" (QOL-02), ascending.
    pub shown: Vec<usize>,
    // QOL-04 suggested models (`crate::fit_suggest`).
    /// The library models ranked for the curve, best first (empty until ranked).
    pub suggestions: Vec<crate::fit_suggest::ModelRank>,
    /// The ranking running in the background, if any.
    pub suggesting: Option<JobId>,
    /// The user chose the model since the workbench opened (a ranking then does not
    /// preselect its best).
    pub model_picked: bool,
    // QOL-03 fit by hand (`crate::fit_handles`).
    /// Points of the curve (by index, ascending) left out of the fits; the project keeps
    /// them.
    pub excluded: Vec<usize>,
    /// The record of the fit the workbench was opened on ("Change parameters…",
    /// [`Session::workbench_open_record`]): keeping a row replaces that fit in place.
    pub record: Option<usize>,
    /// Where a kept fit puts its results; for a fit opened from a record, that record's.
    pub destination: crate::operations::FitDestination,
    pub(crate) next_row_number: usize,
    /// Running parameter contour job, if any.
    pub contour_job: Option<JobId>,
    /// Most recently requested parameter contour.
    pub contour: Option<crate::fit_compare::FitContour>,
}

/// A global or surface fit computed without changing the project.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeTrial {
    /// Operation settings at the time of the try.
    pub options: crate::operations::FitOptions,
    /// Report, curve or grid, and (for surfaces) residual sheet.
    pub output: crate::operations::Output,
    pub(crate) inputs: crate::operations::Inputs,
    revision: u64,
}

impl ModeTrial {
    fn compute(
        project: &Project,
        target: FitTarget,
        options: crate::operations::FitOptions,
        revision: u64,
        progress: &crate::jobs::Progress,
    ) -> OpResult<Self> {
        use crate::operations::{FitKind, FitOp, Operation};
        let g = project
            .graph_pos(target.graph)
            .ok_or("The fit graph no longer exists.")?;
        let (l, p) = (target.layer, target.plot);
        if options.graph != Some(target.graph) {
            return Err("The fit belongs to another graph.".into());
        }
        let plots: Vec<_> = options.plots.iter().map(|&[l, p]| (l, p)).collect();
        let inputs = match options.mode {
            FitKind::Global => {
                crate::fitting::fit_inputs(project, g, &plots, &crate::FitWeighting::None)?
            }
            FitKind::Surface => {
                let input =
                    crate::fitting::fit_inputs(project, g, &[(l, p)], &crate::FitWeighting::None)?;
                let source = options.surface_source(project, &input)?;
                let (input, _) = crate::fit_modes::surface_options(
                    project,
                    &source,
                    &options.surface_request(),
                )?;
                input
            }
            FitKind::Single => return Err("Choose Global fit or Surface fit.".into()),
        };
        let json = serde_json::to_value(&options).map_err(|e| e.to_string())?;
        let output = FitOp.compute_with(project, &inputs, &json, progress)?;
        Ok(Self {
            options,
            inputs,
            output,
            revision,
        })
    }
}

impl FitWorkbench {
    /// Mean-spacing default for the current smoothing spline data.
    pub fn default_smoothing(&self, project: &Project) -> OpResult<f64> {
        let data = crate::fit_handles::workbench_data(project, self, &self.request)?;
        Ok(default_smoothing(&data.x))
    }

    /// Identity of this opening of the workbench, even when reopened on the same curve.
    pub fn edit_id(&self) -> u64 {
        self.edit_id
    }

    fn add_mode_trial(&mut self, trial: ModeTrial) -> usize {
        let row = self.mode_rows.len();
        self.options = trial.options.clone();
        self.mode_rows.push(trial);
        self.mode_row = Some(row);
        row
    }
    /// Parameter names and starting constraints for the selected mode and model.
    pub fn mode_specs(
        &self,
        project: &Project,
    ) -> OpResult<Vec<(String, crate::operations::FitParamOptions)>> {
        if self.mode == crate::FitMode::Single {
            if NonparametricKind::from_id(&self.request.function).is_some() {
                return Ok(Vec::new());
            }
            let f = crate::fit_modes::mode_function(project, &self.request.function)?;
            return Ok(f
                .names()
                .into_iter()
                .map(str::to_owned)
                .zip(
                    crate::fit_handles::start_specs(project, self)?
                        .into_iter()
                        .map(Into::into),
                )
                .collect());
        }
        let o = &self.options;
        let g = project
            .graph_pos(self.target.graph)
            .ok_or("The fit graph no longer exists.")?;
        let (l, p) = (self.target.layer, self.target.plot);
        let (names, specs) = if self.mode == crate::FitMode::Surface {
            let f = novaplot_analysis::library::surface_by_id(&o.function)
                .ok_or("Choose a surface model.")?;
            let inputs =
                crate::fitting::fit_inputs(project, g, &[(l, p)], &crate::FitWeighting::None)?;
            let source = o.surface_source(project, &inputs)?;
            let d = crate::fit_modes::surface_data(project, &source)?;
            (
                f.param_names()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                f.default_specs(&d.x, &d.y, &d.z),
            )
        } else {
            let req = o.request();
            let f = crate::fit_modes::mode_function(project, &req.function)?;
            let (l, p) = if self.mode == crate::FitMode::Global {
                o.plots.first().map_or((l, p), |v| (v[0], v[1]))
            } else {
                (l, p)
            };
            let d = crate::fitting::fit_data_of(project, g, l, p, &req)?;
            (
                f.names().into_iter().map(str::to_owned).collect(),
                f.default_specs(&d.x, &d.y),
            )
        };
        let specs = o.request().params.unwrap_or(specs);
        let specs = crate::fitting::with_starts(specs, &o.fitted)
            .into_iter()
            .map(Into::into);
        Ok(names.into_iter().zip(specs).collect())
    }

    /// The row with the smallest AIC (the best trade-off of fit and number of parameters).
    pub fn best_by_aic(&self) -> Option<usize> {
        self.akaike().iter().position(|&(d, _)| d == 0.0)
    }

    fn add_trial(&mut self, mut trial: FitTrial) -> usize {
        if self.request == trial.request && self.excluded == trial.request.excluded {
            self.points = Ok(trial.points);
        }
        if trial.request.comparison.name.is_empty() {
            trial.request.comparison.name = format!("{} {}", trial.function, self.next_row_number);
        }
        self.next_row_number += 1;
        let row = self.rows.len();
        self.rows.push(trial);
        self.current = Some(row);
        row
    }
}

/// Owner of the workbench's preview jobs.
const OWNER: &str = "fit_workbench";

impl Session {
    /// Opens the workbench on plot `plot` of layer `layer` of graph `graph` (its table starts
    /// empty), with `function` as the model.
    pub fn workbench_open(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        function: &str,
    ) -> OpResult<()> {
        let g = self.graph(graph)?;
        g.layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| format!("Graph {} has no plot layer:{layer}/plot:{plot}.", g.name))?;
        self.project.assign_ids();
        self.workbench_close();
        self.fit_workbench = Some(FitWorkbench {
            edit_id: crate::timeline::new_state_id(),
            mode: crate::FitMode::Single,
            error: None,
            options: Default::default(),
            x_error: String::new(),
            mode_rows: Vec::new(),
            mode_row: None,
            target: FitTarget {
                graph: self.project.graphs[graph].doc.id,
                layer,
                plot,
            },
            request: FitRequest {
                function: function.to_owned(),
                ..FitRequest::default()
            },
            rows: Vec::new(),
            current: None,
            points: Ok(0),
            auto_fit: false,
            running: None,
            shown: Vec::new(),
            suggestions: Vec::new(),
            suggesting: None,
            model_picked: false,
            excluded: Vec::new(),
            record: None,
            destination: Default::default(),
            next_row_number: 1,
            contour_job: None,
            contour: None,
        });
        self.workbench_count_points();
        Ok(())
    }

    /// "Change parameters…" of a fit: opens the workbench on the curve of the single fit of
    /// record `record`, with the record's options as the request and its last fitted values
    /// as start values. Keeping a row then replaces the fit in place (one undo step).
    pub fn workbench_open_record(&mut self, record: usize) -> OpResult<()> {
        let r = self
            .project
            .operations
            .get(record)
            .ok_or_else(|| format!("There is no operation record {record}."))?;
        if r.op != "fit" {
            return Err(format!("Record {record} is not a fit (it is '{}').", r.op));
        }
        let o: crate::operations::FitOptions = crate::operations::read_options(&r.options)?;
        let g = o
            .graph
            .and_then(|id| self.project.graph_pos(id))
            .ok_or("The graph of this fit no longer exists.")?;
        let [l, p] = *o.plots.first().ok_or("The fit names no plot.")?;
        if o.mode != crate::operations::FitKind::Single {
            let surface = o.mode == crate::operations::FitKind::Surface;
            self.workbench_open(g, l, p, if surface { "Gauss" } else { &o.function })?;
            self.workbench_set_mode(if surface {
                crate::FitMode::Surface
            } else {
                crate::FitMode::Global
            })?;
            let w = self.fit_workbench.as_mut().expect("just opened");
            w.destination = o.destination;
            w.options = o;
            w.record = Some(record);
            return Ok(());
        }
        let mut request = o.request();
        if NonparametricKind::from_id(&request.function).is_none() {
            let f = crate::fit_modes::mode_function(&self.project, &request.function)?;
            let specs = match request.params.take() {
                Some(s) => s,
                None => {
                    let data = crate::fitting::fit_data_of(&self.project, g, l, p, &request)?;
                    f.default_specs(&request.model_x(&data.x)?, &data.y)
                }
            };
            request.params = Some(crate::fitting::with_starts(specs, &o.fitted));
        }
        self.workbench_open(g, l, p, &request.function)?;
        let w = self.fit_workbench.as_mut().expect("just opened");
        w.excluded.clone_from(&request.excluded);
        w.request = request;
        w.record = Some(record);
        w.destination = o.destination;
        w.model_picked = true;
        self.workbench_count_points();
        Ok(())
    }

    /// Switches the workbench to a fitting mode on the same plot.
    pub fn workbench_set_mode(&mut self, mode: crate::FitMode) -> OpResult<()> {
        use crate::operations::{FitKind, FitOptions};
        let (g, l, p) = self.workbench_target()?;
        let w = self.fit_workbench.as_ref().expect("checked");
        if w.mode == mode {
            return Ok(());
        }
        let graph = &self.project.graphs[g];
        let plot = graph
            .layers
            .get(l)
            .and_then(|ly| ly.plots.get(p))
            .ok_or("The fit plot no longer exists.")?;
        let mut options = FitOptions::single(graph.doc.id, l, p, &w.request);
        match mode {
            crate::FitMode::Global => {
                options.mode = FitKind::Global;
                if NonparametricKind::from_id(&options.function).is_some()
                    || by_id(&options.function).is_some_and(|f| f.single_only())
                {
                    options.function = "Gauss".into();
                    options.params.clear();
                }
                options.smoothing = None;
                options.center_scale = false;
                options.shared =
                    vec![
                        false;
                        crate::fit_modes::mode_function(&self.project, &options.function)?
                            .names()
                            .len()
                    ];
                options.plots = graph.layers[l]
                    .plots
                    .iter()
                    .enumerate()
                    .filter(|(_, q)| {
                        self.project
                            .source_index(&q.source)
                            .is_none_or(|b| self.fit_report_graph(b).is_none())
                    })
                    .map(|(i, _)| [l, i])
                    .collect();
                options.weighting.clear();
            }
            crate::FitMode::Surface => {
                options = FitOptions {
                    mode: FitKind::Surface,
                    graph: Some(graph.doc.id),
                    plots: vec![[l, p]],
                    function: "Gauss2D".into(),
                    ..Default::default()
                };
                if !plot.kind.is_field() {
                    options.z_column = self
                        .project
                        .source_sheet(&plot.source)
                        .and_then(|wb| {
                            wb.columns
                                .iter()
                                .find(|c| c.meta.role == novaplot_data::ColumnRole::Z)
                        })
                        .map_or_else(String::new, |c| c.meta.short_name.clone());
                }
            }
            _ => {}
        }
        self.workbench_stop();
        self.workbench_cancel_contour();
        let w = self.fit_workbench.as_mut().expect("checked");
        if let Some(id) = w.suggesting.take() {
            self.jobs.cancel(id);
        }
        w.mode = mode;
        w.options = options;
        w.mode_row = None;
        w.model_picked = true;
        w.record = None;
        Ok(())
    }

    /// Computes a global or surface preview and appends its output to the workbench table.
    pub fn workbench_try_mode(
        &mut self,
        options: crate::operations::FitOptions,
    ) -> OpResult<usize> {
        let target = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?
            .target;
        let trial = ModeTrial::compute(
            &self.project,
            target,
            options,
            self.revision(),
            &Default::default(),
        )?;
        let mode = if trial.options.mode == crate::operations::FitKind::Surface {
            crate::FitMode::Surface
        } else {
            crate::FitMode::Global
        };
        self.workbench_set_mode(mode)?;
        Ok(self
            .fit_workbench
            .as_mut()
            .expect("checked")
            .add_mode_trial(trial))
    }

    /// Runs the configured global or surface fit on a snapshot. Closing the workbench,
    /// switching modes or changing the options discards a pending preview.
    pub fn workbench_try_mode_in_background(&mut self) -> OpResult<JobId> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let target = w.target;
        let options = w.options.clone();
        let revision = self.revision();
        let (g, l, p) = self.workbench_target()?;
        let plots = match options.mode {
            crate::operations::FitKind::Surface => vec![(l, p)],
            _ => options.plots.iter().map(|&[l, p]| (l, p)).collect(),
        };
        let docs = self.fit_documents(g, &plots)?;
        self.workbench_stop();
        let id = self.spawn_job(
            format!("Fit {}", options.function),
            JobKind::Preview(OWNER.into()),
            &docs,
            move |project, progress| {
                let trial = ModeTrial::compute(project, target, options, revision, progress)?;
                Ok(Box::new(move |s: &mut Session| {
                    let w = s
                        .fit_workbench
                        .as_mut()
                        .filter(|w| w.target == target && w.options == trial.options)
                        .ok_or("The fit workbench settings changed.")?;
                    let message = trial.output.message.clone();
                    w.add_mode_trial(trial);
                    w.running = None;
                    Ok(message)
                }) as Apply)
            },
        );
        self.fit_workbench.as_mut().expect("open").running = Some(id);
        Ok(id)
    }

    /// Keeps the chosen global or surface preview in one operation. Recomputes if the
    /// project changed since the preview, so the report describes the current inputs.
    pub fn workbench_keep_mode(&mut self, row: usize) -> OpResult<crate::operations::OpOutcome> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let t = w
            .mode_rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        let record = w.record;
        self.check_mode_record(t, record)?;
        let mut options = t.options.clone();
        options.destination = mode_destination(w.destination);
        let json = serde_json::to_value(&options).map_err(|e| e.to_string())?;
        let inputs = t.inputs.clone();
        let output = if t.revision == self.revision() && record.is_none() {
            t.output.clone()
        } else {
            use crate::operations::{FitOp, Operation};
            FitOp.compute_in_range(&self.project, &inputs, &json, &Default::default())?
        };
        self.apply_kept_fit(record, inputs, json, output)
    }

    fn check_mode_record(&self, t: &ModeTrial, record: Option<usize>) -> OpResult<()> {
        if let Some(record) = record {
            let original = self.project.operations.get(record)
                .filter(|r| r.op == "fit" && r.inputs.sheet == t.inputs.sheet)
                .ok_or("The source of the original fit changed. Open the workbench on the data to keep a new fit.")?;
            let o: crate::operations::FitOptions =
                crate::operations::read_options(&original.options)?;
            if o.plots != t.options.plots || o.mode != t.options.mode || o.graph != t.options.graph
            {
                return Err("The datasets differ from the original fit. Open the workbench on the data to keep a new fit.".into());
            }
        }
        Ok(())
    }

    /// Keeps a workbench row as a cancellable job. Uses the preview when it is current,
    /// and recomputes a stale mode preview or a replacement fit on the worker.
    pub fn workbench_keep_in_background(&mut self, row: usize) -> OpResult<JobId> {
        use crate::operations::{FitOp, FitOptions, Operation, Output};
        let (g, l, p) = self.workbench_target()?;
        let w = self.fit_workbench.as_ref().expect("checked");
        let record = w.record;
        let original = record
            .map(|i| {
                self.project
                    .operations
                    .get(i)
                    .filter(|r| r.op == "fit")
                    .cloned()
                    .ok_or("The original fit no longer exists.")
            })
            .transpose()?;
        let missing = || format!("The table of fits has no row {row}.");
        let (options, inputs, single, cached) = if w.mode == crate::FitMode::Single {
            let t = w.rows.get(row).ok_or_else(missing)?;
            let inputs = match &original {
                Some(r) => r.inputs.clone(),
                None => {
                    crate::fitting::fit_inputs(&self.project, g, &[(l, p)], &t.request.weights)?
                }
            };
            let mut options = FitOptions::single(w.target.graph, l, p, &t.request);
            options.destination = w.destination;
            (options, inputs, record.is_none().then(|| t.clone()), None)
        } else {
            let t = w.mode_rows.get(row).ok_or_else(missing)?;
            self.check_mode_record(t, record)?;
            let mut options = t.options.clone();
            options.destination = mode_destination(w.destination);
            (
                options,
                t.inputs.clone(),
                None,
                (t.revision == self.revision() && record.is_none()).then(|| t.output.clone()),
            )
        };
        let plots = options
            .plots
            .iter()
            .map(|&[l, p]| (l, p))
            .collect::<Vec<_>>();
        let mut docs = self.fit_documents(g, &plots)?;
        docs.extend(options.comparison.validation.documents(self)?);
        docs.push(inputs.sheet);
        if let Some(r) = &original {
            docs.extend(&r.output_sheets);
        }
        docs.sort_unstable();
        docs.dedup();
        let label = format!("Keep {} fit", options.function);
        let destination = options.destination;
        let json = serde_json::to_value(options).map_err(|e| e.to_string())?;
        self.workbench_stop();
        let id = self.spawn_job(label, JobKind::Run, &docs, move |project, progress| {
            progress.check()?;
            let output = if let Some(output) = cached {
                output
            } else if let Some(trial) = single {
                let sheets = crate::fitting::single_fit_sheets(project, g, l, p, &trial)?;
                let columns = if destination == crate::operations::FitDestination::DataSheet {
                    crate::fitting::fit_value_columns(project, g, l, p, &trial)?
                } else {
                    Vec::new()
                };
                Output {
                    columns,
                    sheets: vec![sheets.report, sheets.curve],
                    message: sheets.message,
                    ..Default::default()
                }
            } else {
                FitOp.compute_in_range(project, &inputs, &json, progress)?
            };
            Ok(Box::new(move |s| {
                if record.and_then(|i| s.project.operations.get(i)) != original.as_ref() {
                    return Err("The original fit changed while the job was running.".into());
                }
                Ok(s.apply_kept_fit(record, inputs, json, output)?.message)
            }))
        });
        self.fit_workbench.as_mut().expect("open").running = Some(id);
        Ok(id)
    }

    /// Sets where kept fits put their results. A workbench opened on a kept fit replaces
    /// that fit in place, so its destination cannot change.
    pub fn workbench_set_destination(
        &mut self,
        destination: crate::operations::FitDestination,
    ) -> OpResult {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        if w.record.is_some() && w.destination != destination {
            return Err("This workbench replaces a kept fit in place; its results stay where they are. Open the fit workbench on the data to keep a fit elsewhere.".into());
        }
        w.destination = destination;
        Ok(format!("Kept fits go to: {}.", destination.label()))
    }

    /// Where the kept fit of record `record` put its results, for a message: "report
    /// FitNL1 and curve FitNLCurve1 in Book1; columns Fit of B, Residual of B at the end of
    /// Book1 › Data". `None` if the record does not exist.
    pub fn fit_record_places(&self, record: usize) -> Option<String> {
        let r = self.project.operations.get(record)?;
        let sheets: Vec<&crate::Workbook> = r
            .output_sheets
            .iter()
            .filter_map(|&id| self.project.sheet(id))
            .collect();
        let mut parts = Vec::new();
        if let Some(first) = sheets.first() {
            let names: Vec<&str> = sheets.iter().map(|w| w.sheet_name()).collect();
            let what = match names.as_slice() {
                [report, curve] => format!("report {report} and curve {curve}"),
                _ => format!("sheets {}", names.join(", ")),
            };
            parts.push(format!("{what} in {}", first.book_name()));
        }
        if !r.outputs.is_empty()
            && let Some(wb) = self.project.sheet(r.inputs.sheet)
        {
            let names: Vec<&str> = r
                .outputs
                .iter()
                .filter_map(|c| wb.column(c))
                .map(|c| c.meta.display_name())
                .collect();
            parts.push(format!(
                "columns {} at the end of {} › {}",
                names.join(", "),
                wb.book_name(),
                wb.sheet_name()
            ));
        }
        Some(parts.join("; "))
    }

    /// The workbench's curve as (graph index, layer, plot), or why there is none.
    pub(crate) fn workbench_target(&self) -> OpResult<(usize, usize, usize)> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let g = self
            .project
            .graph_pos(w.target.graph)
            .ok_or("The graph of the fit workbench no longer exists.")?;
        Ok((g, w.target.layer, w.target.plot))
    }

    /// Fits `request` (it becomes the workbench's current request) and adds it to the table.
    /// The project is not changed. Returns the new row.
    pub fn workbench_try(&mut self, mut request: FitRequest) -> OpResult<usize> {
        request.excluded.clone_from(
            &self
                .fit_workbench
                .as_ref()
                .ok_or("The fit workbench is not open.")?
                .excluded,
        );
        self.workbench_try_requested(request)
    }

    /// Tries a request with its explicit point exclusions and adopts them in the workbench.
    pub fn workbench_try_requested(&mut self, mut request: FitRequest) -> OpResult<usize> {
        let (g, l, p) = self.workbench_target()?;
        request.excluded.sort_unstable();
        request.excluded.dedup();
        let trial = self.fit_try(g, l, p, &request);
        let w = self.fit_workbench.as_mut().expect("checked");
        w.model_picked |= w.request.function != request.function;
        w.excluded.clone_from(&request.excluded);
        w.request = request;
        self.workbench_count_points();
        let w = self.fit_workbench.as_mut().expect("checked");
        Ok(w.add_trial(trial?))
    }

    /// [`workbench_try`](Self::workbench_try) as a preview job: the row is added when the fit
    /// arrives (in [`Session::poll_jobs`]); a newer try cancels an older one still running.
    pub fn workbench_try_in_background(&mut self, mut request: FitRequest) -> OpResult<JobId> {
        request.excluded.clone_from(
            &self
                .fit_workbench
                .as_ref()
                .ok_or("The fit workbench is not open.")?
                .excluded,
        );
        self.workbench_try_request_in_background(request)
    }

    pub(crate) fn workbench_try_request_in_background(
        &mut self,
        request: FitRequest,
    ) -> OpResult<JobId> {
        let (g, l, p) = self.workbench_target()?;
        let graph = self.project.graphs[g].doc.id;
        let mut docs = self.fit_documents(g, &[(l, p)])?;
        docs.extend(request.comparison.validation.documents(self)?);
        docs.sort_unstable();
        docs.dedup();
        if let Some(w) = self.fit_workbench.as_mut() {
            w.excluded.clone_from(&request.excluded);
            w.request = request.clone();
        }
        let target = FitTarget {
            graph,
            layer: l,
            plot: p,
        };
        self.workbench_count_points();
        let label = format!("Fit {}", request.function);
        self.workbench_stop();
        let id = self.spawn_job(
            label,
            JobKind::Preview(OWNER.into()),
            &docs,
            move |project, progress| {
                let trial = progress.analysis(0.0, 1.0, |handle| {
                    crate::fitting::fit_trial(project, g, l, p, &request, &[], Some(handle))
                })?;
                Ok(Box::new(move |s: &mut Session| {
                    let w = s
                        .fit_workbench
                        .as_mut()
                        .filter(|w| w.target == target)
                        .ok_or("The fit workbench was closed.")?;
                    let msg = if trial.nonparametric.is_some() {
                        format!(
                            "Fitted {}: R² = {}, RMSE = {}.",
                            trial.function,
                            fmt(trial.result.r_squared),
                            fmt(trial.rmse)
                        )
                    } else {
                        format!(
                            "Fitted {}: R² = {}, AIC = {}.",
                            trial.function,
                            fmt(trial.result.r_squared),
                            fmt(trial.result.aic)
                        )
                    };
                    w.add_trial(trial);
                    w.running = None;
                    Ok(msg)
                }) as Apply)
            },
        );
        if let Some(w) = self.fit_workbench.as_mut() {
            w.running = Some(id);
        }
        Ok(id)
    }

    /// Checks `request` and makes it the workbench's request, without fitting: the function
    /// must exist (library or `user:<id>`), the weighting column must be usable and the X
    /// range must be finite and contain points of the curve. On an error nothing changes.
    pub fn workbench_set_request(&mut self, mut request: FitRequest) -> OpResult<()> {
        self.workbench_target()?;
        request.validate_model_options()?;
        if user_function_id(&request.function).is_some() {
            if self.user_function(&request.function).is_none() {
                return Err(format!(
                    "There is no user fit function '{}'. Define it first.",
                    request.function
                ));
            }
        } else if by_id(&request.function).is_none()
            && NonparametricKind::from_id(&request.function).is_none()
        {
            return Err(format!("There is no fit function '{}'.", request.function));
        }
        if let Some((a, b)) = request.x_range
            && !(a.is_finite() && b.is_finite())
        {
            return Err("The X range needs two finite numbers.".into());
        }
        if let Some(specs) = request
            .params
            .as_deref()
            .filter(|s| !s.is_empty() || NonparametricKind::from_id(&request.function).is_none())
        {
            let f = crate::fit_modes::mode_function(&self.project, &request.function)?;
            crate::fitting::checked_specs_named(
                &request.function,
                &f.names(),
                Some(specs),
                Vec::new,
            )?;
        }
        let w = self.fit_workbench.as_ref().expect("checked");
        request.excluded.clone_from(&w.excluded);
        let data = crate::fit_handles::workbench_data(&self.project, w, &request)?;
        if data.x.is_empty() {
            return Err(match request.x_range {
                Some((a, b)) => format!(
                    "No point of the curve lies in the X range {} to {}.",
                    fmt(a.min(b)),
                    fmt(a.max(b))
                ),
                None => "The curve has no points to fit.".into(),
            });
        }
        let w = self.fit_workbench.as_mut().expect("checked");
        w.model_picked |= w.request.function != request.function;
        w.request = request;
        w.points = Ok(data.x.len());
        Ok(())
    }

    /// Changes coverage for the current curve preview and its row without fitting again.
    pub fn workbench_set_band(
        &mut self,
        band: crate::FitBand,
        level: f64,
        simultaneous: bool,
    ) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        let request = crate::FitRequest {
            band,
            band_level: level,
            band_simultaneous: simultaneous,
            ..w.request.clone()
        };
        request.validate_band()?;
        w.request = request;
        if let Some(t) = w.current.and_then(|i| w.rows.get_mut(i)) {
            t.request.band = band;
            t.request.band_level = level;
            t.request.band_simultaneous = simultaneous;
        }
        Ok(())
    }

    /// Updates [`FitWorkbench::points`] for the current request.
    fn workbench_count_points(&mut self) {
        self.workbench_recount();
    }

    /// Switches auto fit on or off: when on, the window tries the request in the background
    /// whenever it changes.
    pub fn workbench_set_auto_fit(&mut self, on: bool) -> OpResult<()> {
        self.fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?
            .auto_fit = on;
        Ok(())
    }

    /// Stops the try running in the background, if any (no row is added).
    pub fn workbench_stop(&mut self) {
        if let Some(id) = self.fit_workbench.as_mut().and_then(|w| w.running.take()) {
            self.jobs.cancel(id);
        }
    }

    /// Forgets the running try once its job has ended (called by [`Session::poll_jobs`]).
    pub(crate) fn workbench_jobs_polled(&mut self) {
        let running: Vec<JobId> = self.jobs.running().iter().map(|j| j.id).collect();
        if let Some(w) = self.fit_workbench.as_mut()
            && w.running.is_some_and(|id| !running.contains(&id))
        {
            w.running = None;
        }
        if let Some(w) = self.fit_workbench.as_mut()
            && w.suggesting.is_some_and(|id| !running.contains(&id))
        {
            w.suggesting = None;
        }
        if let Some(w) = self.fit_workbench.as_mut()
            && w.contour_job.is_some_and(|id| !running.contains(&id))
        {
            w.contour_job = None;
        }
    }

    /// The X range of the workbench curve's layer as the graph shows it (lower first).
    pub fn workbench_view_x_range(&self) -> OpResult<(f64, f64)> {
        let (g, l, _) = self.workbench_target()?;
        let built = build_scene(
            &self.project.graphs[g],
            &self.project,
            &SceneOptions::default(),
        );
        let x = &built.layers.get(l).ok_or("The layer is not drawn.")?.x;
        if !(x.lo.is_finite() && x.hi.is_finite() && x.lo != x.hi) {
            return Err("The graph shows no X range.".into());
        }
        Ok((x.lo.min(x.hi), x.lo.max(x.hi)))
    }
}

/// A model the workbench can fit.
#[derive(Debug, Clone, PartialEq)]
pub struct FitModel {
    /// What [`FitRequest::function`] holds for it (`Gauss`, `user:<id>`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Category ("Peak Functions", …; "User" for user functions).
    pub category: String,
    /// The formula.
    pub formula: String,
    /// One-sentence description.
    pub description: String,
    /// Model kind, used by clients to choose the controls and statistics to show.
    pub kind: &'static str,
    /// Whether this model is available only in single-curve mode.
    pub single_only: bool,
}

/// Category of the user functions in [`fit_models`].
pub const USER_CATEGORY: &str = "User";

/// The models whose id, name, category or description contains `query` (case-insensitive;
/// empty: all): the project's user functions first, then the library in its order. The same
/// list as MCP `list_fit_functions`.
pub fn fit_models(project: &Project, query: &str) -> Vec<FitModel> {
    let q = query.trim().to_lowercase();
    let user = project.user_functions.iter().map(|f| FitModel {
        id: format!("{USER_PREFIX}{}", f.id),
        name: f.name.clone(),
        category: USER_CATEGORY.into(),
        formula: f.formula.clone(),
        description: f.description.clone(),
        kind: "parametric",
        single_only: false,
    });
    let library = functions().iter().map(|f| FitModel {
        id: f.id.into(),
        name: f.name.into(),
        category: f.category.name().into(),
        formula: f.formula.into(),
        description: f.description.into(),
        kind: "parametric",
        single_only: f.single_only(),
    });
    let nonparametric = NonparametricKind::ALL.into_iter().map(|m| FitModel {
        id: m.id().into(),
        name: m.name().into(),
        category: "Nonparametric".into(),
        formula: String::new(),
        description: m.description().into(),
        kind: if m == NonparametricKind::SmoothingSpline {
            "smoothing_spline"
        } else {
            "interpolant"
        },
        single_only: true,
    });
    user.chain(library)
        .chain(nonparametric)
        .filter(|m| {
            q.is_empty()
                || [&m.id, &m.name, &m.category, &m.description]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
        })
        .collect()
}

/// The model with id `id` (case-insensitive; user functions as `user:<id>`), if any.
pub fn fit_model(project: &Project, id: &str) -> Option<FitModel> {
    fit_models(project, "")
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(id))
}

/// The library polynomials by degree (1 to [`MAX_POLYNOMIAL_DEGREE`]).
const POLYNOMIALS: [&str; 9] = [
    "Line", "Parabola", "Cubic", "Poly4", "Poly5", "Poly6", "Poly7", "Poly8", "Poly9",
];

/// The highest polynomial degree of the library.
pub const MAX_POLYNOMIAL_DEGREE: usize = POLYNOMIALS.len();

/// The library function of the polynomial of degree `degree` (1 = straight line).
pub fn polynomial_model(degree: usize) -> Option<&'static str> {
    degree
        .checked_sub(1)
        .and_then(|i| POLYNOMIALS.get(i))
        .copied()
}

/// The degree of polynomial model `id`, if it is one.
pub fn polynomial_degree(id: &str) -> Option<usize> {
    POLYNOMIALS
        .iter()
        .position(|p| p.eq_ignore_ascii_case(id))
        .map(|i| i + 1)
}

/// The columns of the workbench curve's worksheet that can hold σ for instrumental
/// weighting: all but the curve's X and Y.
pub fn weight_columns(project: &Project, w: &FitWorkbench) -> Vec<String> {
    let Some(p) = project
        .graph(w.target.graph)
        .and_then(|g| g.layers.get(w.target.layer))
        .and_then(|l| l.plots.get(w.target.plot))
    else {
        return Vec::new();
    };
    project
        .source_sheet(&p.source)
        .map(|wb| {
            wb.columns
                .iter()
                .map(|c| c.meta.short_name.clone())
                .filter(|c| *c != p.x_column && *c != p.y_column)
                .collect()
        })
        .unwrap_or_default()
}

impl Session {
    /// Keeps row `row` of the table: its report sheet, curve sheet and curve plot, as one
    /// undo step (without fitting again). The table stays, so another model can be kept too.
    /// Opened on a fit ([`workbench_open_record`](Self::workbench_open_record)), the row
    /// replaces that fit's sheets in place instead.
    pub fn workbench_keep(&mut self, row: usize) -> OpResult<FitOutcome> {
        let (g, l, p) = self.workbench_target()?;
        let trial = self
            .fit_workbench
            .as_ref()
            .and_then(|w| w.rows.get(row))
            .cloned()
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        let replace = self
            .fit_workbench
            .as_ref()
            .and_then(|w| w.record)
            .filter(|&r| {
                self.project
                    .operations
                    .get(r)
                    .is_some_and(|r| r.op == "fit")
            });
        let destination = self
            .fit_workbench
            .as_ref()
            .map(|w| w.destination)
            .unwrap_or_default();
        let Some(record) = replace else {
            return self.fit_commit_to(g, l, p, &trial, destination);
        };
        let mut options = crate::operations::FitOptions::single(
            self.project.graphs[g].doc.id,
            l,
            p,
            &trial.request,
        );
        options.destination = destination;
        let options = serde_json::to_value(&options).map_err(|e| e.to_string())?;
        let out = self.rerun_with(record, options)?;
        let curve_name = self.project.workbooks[out.sheets[1]].name.clone();
        let index = self.project.graphs[g].layers[l]
            .plots
            .iter()
            .position(|q| q.source == curve_name)
            .unwrap_or(0);
        Ok(FitOutcome {
            function: trial.function.clone(),
            formula: trial.formula.clone(),
            parameters: trial.parameters.clone(),
            result: trial.result.clone(),
            effective_dof: trial.nonparametric.as_ref().and_then(|f| f.effective_dof),
            smoothing: trial.nonparametric.as_ref().and_then(|f| f.smoothing),
            rmse: trial.rmse,
            report_sheet: out.sheets[0],
            curve_sheet: out.sheets[1],
            curve_plot: novaplot_core::props::ObjectPath::parse(&format!("layer:{l}/plot:{index}")),
            message: out.message,
            record: Some(record),
        })
    }

    /// Removes row `row` from the table.
    pub fn workbench_remove(&mut self, row: usize) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        let mode_rows = matches!(w.mode, crate::FitMode::Global | crate::FitMode::Surface);
        let selected = if mode_rows {
            if row >= w.mode_rows.len() {
                return Err(format!("The table of fits has no row {row}."));
            }
            w.mode_rows.remove(row);
            &mut w.mode_row
        } else {
            if row >= w.rows.len() {
                return Err(format!("The table of fits has no row {row}."));
            }
            w.rows.remove(row);
            &mut w.current
        };
        *selected = selected.and_then(|c| match c.cmp(&row) {
            std::cmp::Ordering::Less => Some(c),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(c - 1),
        });
        if mode_rows {
            return Ok(());
        }
        w.shown = w
            .shown
            .iter()
            .filter(|&&r| r != row)
            .map(|&r| if r > row { r - 1 } else { r })
            .collect();
        w.contour = None;
        self.workbench_cancel_contour();
        Ok(())
    }

    /// Closes the workbench (the table is dropped; kept fits stay in the project).
    pub fn workbench_close(&mut self) {
        self.workbench_stop();
        self.workbench_cancel_contour();
        if let Some(w) = self.fit_workbench.take() {
            if let Some(id) = w.suggesting {
                self.jobs.cancel(id);
            }
            self.history.discard_fit_edits(&self.project);
        }
    }
}

/// What the curve panel of the workbench draws of one fit (QOL-01): the fitted points, the
/// fitted curve on a fine grid with its selected band, and the residuals per point.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FitCurve {
    /// X of the fitted points.
    pub data_x: Vec<f64>,
    /// Y of the fitted points.
    pub data_y: Vec<f64>,
    /// Residual y − f(x) of each fitted point.
    pub residuals: Vec<f64>,
    /// The fine grid, from the smallest to the largest fitted x.
    pub x: Vec<f64>,
    /// The fitted curve on the grid.
    pub y: Vec<f64>,
    /// Half-width of the selected band, empty when no band is drawn.
    pub band: Vec<f64>,
}

/// The curve of `trial` fitted to `target` of `project`, on a grid of `points` points (at
/// least 2; [`crate::fitting::CURVE_POINTS`] as in the kept curve sheet).
pub fn fit_curve(
    project: &crate::Project,
    target: FitTarget,
    trial: &FitTrial,
    points: usize,
) -> OpResult<FitCurve> {
    project
        .graph_pos(target.graph)
        .ok_or("The graph of the fit workbench no longer exists.")?;
    let data = &trial.data;
    if data.x.is_empty() {
        return Err("The curve has no points to fit.".into());
    }
    let grid = crate::fitting::fit_grid(&data.x, points.max(2));
    let y = trial.evaluate(project, &grid)?;
    let band = crate::fitting::fit_band_widths(project, trial, &grid)?;
    Ok(FitCurve {
        data_x: data.x.clone(),
        data_y: data.y.clone(),
        residuals: trial.result.residuals.clone(),
        x: grid,
        y,
        band,
    })
}

impl FitWorkbench {
    /// Robust weight at a source point of the current row, if it took part in the fit.
    pub fn robust_weight(&self, point: usize) -> Option<f64> {
        let t = self.rows.get(self.current?)?;
        let i = t.point_indices.binary_search(&point).ok()?;
        t.result.robust_weights.get(i).copied()
    }

    /// The curve of row `row` ([`fit_curve`] with [`crate::fitting::CURVE_POINTS`] points).
    pub fn curve(&self, project: &crate::Project, row: usize) -> OpResult<FitCurve> {
        let trial = self
            .rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        fit_curve(project, self.target, trial, crate::fitting::CURVE_POINTS)
    }

    /// Row `row`'s parameters and statistics as tab-separated text (a header line, one line
    /// per parameter with value, standard error and relative error in %, then R², adjusted
    /// R², reduced χ², RMSE, AIC, BIC and the number of points), for the clipboard.
    pub fn parameters_text(&self, row: usize) -> OpResult<String> {
        let t = self
            .rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        let fmt = crate::fitting::fmt;
        let mut s = if t.nonparametric.is_some() {
            String::from("Statistic\tValue\n")
        } else {
            String::from("Parameter\tValue\tStandard Error\tRelative Error (%)\n")
        };
        if t.request.center_scale {
            s.insert_str(0, &format!("{}\n", t.formula));
        }
        for p in &t.parameters {
            s += &format!(
                "{}\t{}\t{}\t{}\n",
                p.name,
                fmt(p.value),
                fmt(p.std_error),
                fmt(relative_error(p.value, p.std_error))
            );
        }
        for (name, v) in statistics(t) {
            s += &format!("{name}\t{}\n", fmt(v));
        }
        Ok(s)
    }
}

/// The relative error |σ / value| in % (NaN for value 0).
pub fn relative_error(value: f64, std_error: f64) -> f64 {
    if value == 0.0 {
        f64::NAN
    } else {
        (std_error / value).abs() * 100.0
    }
}

/// The goodness-of-fit statistics of `t` the parameters panel shows, with their names.
pub fn statistics(t: &FitTrial) -> Vec<(&'static str, f64)> {
    let r = &t.result;
    if let Some(f) = &t.nonparametric {
        let mut stats = vec![
            ("SSE", r.rss),
            ("R²", r.r_squared),
            ("RMSE", t.rmse),
            ("Points", t.points as f64),
        ];
        if let Some((dof, p)) = f.effective_dof.zip(f.smoothing) {
            stats.extend([("Effective degrees of freedom", dof), ("Smoothing p", p)]);
        }
        return stats;
    }
    vec![
        ("R²", r.r_squared),
        ("Adj. R²", r.adj_r_squared),
        ("Reduced χ²", r.reduced_chi2),
        ("RMSE", t.rmse),
        ("AIC", r.aic),
        ("BIC", r.bic),
        ("Points", t.points as f64),
    ]
}

/// The destination of a global or surface fit: columns of the data sheet are made only by a
/// single fit, so those fits keep their sheets in the data's book then.
fn mode_destination(d: crate::operations::FitDestination) -> crate::operations::FitDestination {
    match d {
        crate::operations::FitDestination::DataSheet => crate::operations::FitDestination::Book,
        d => d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FitWeighting, Project};

    /// The demo graph's measured curve (plot 1: a damped oscillation).
    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.workbench_open(0, 0, 1, "Gauss").unwrap();
        s
    }

    fn request(f: &str) -> FitRequest {
        FitRequest {
            function: f.into(),
            ..FitRequest::default()
        }
    }

    /// F-7 done-when: two models fitted to one curve without a report sheet, compared by AIC,
    /// one kept as a single undo step.
    #[test]
    fn two_models_are_compared_and_one_is_kept() {
        let mut s = session();
        let before = s.project.clone();
        let a = s.workbench_try(request("Gauss")).unwrap();
        let b = s.workbench_try(request("ExpDec1")).unwrap();
        assert_eq!((a, b), (0, 1));
        assert_eq!(s.project, before, "trying changes nothing");
        assert_eq!(s.history.undo_len(), 0);
        let w = s.fit_workbench.as_ref().unwrap();
        let best = w.best_by_aic().unwrap();
        let other = 1 - best;
        assert!(w.rows[best].result.aic <= w.rows[other].result.aic);

        let sheets = s.project.workbooks.len();
        let out = s.workbench_keep(best).unwrap();
        assert_eq!(
            s.project.workbooks.len(),
            sheets + 2,
            "report and curve sheet"
        );
        assert_eq!(s.history.undo_len(), 1, "one undo step");
        assert_eq!(
            out.function,
            s.fit_workbench.as_ref().unwrap().rows[best].function
        );
        assert_eq!(
            out.result,
            s.fit_workbench.as_ref().unwrap().rows[best].result,
            "not fitted again"
        );
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }

    /// Keeping is the same as fitting directly; a failed try adds no row.
    #[test]
    fn keep_equals_fit_plot_and_failures_add_no_row() {
        let mut s = session();
        let row = s.workbench_try(request("Gauss")).unwrap();
        s.workbench_keep(row).unwrap();
        let mut direct = Session::new(Project::demo());
        let mut req = request("Gauss");
        req.comparison.name = "Gauss 1".into();
        direct.fit_plot(0, 0, 1, &req).unwrap();
        assert_eq!(s.project, direct.project);

        assert!(s.workbench_try(request("NoSuchFunction")).is_err());
        assert_eq!(s.fit_workbench.as_ref().unwrap().rows.len(), 1);
        assert_eq!(
            s.fit_workbench.as_ref().unwrap().request.function,
            "NoSuchFunction"
        );
        s.workbench_remove(0).unwrap();
        assert!(s.fit_workbench.as_ref().unwrap().rows.is_empty());
    }

    /// A workbench on the points (0, 1), (1, 3), (2, 2), (3, 5) with a straight line fitted.
    fn line_session() -> Session {
        use novaplot_data::{Column, ColumnMeta, ColumnRole};
        let col = |s: &str, role, v: Vec<f64>| {
            Column::from_f64(v).with_meta(ColumnMeta {
                role,
                ..ColumnMeta::named(s)
            })
        };
        let mut s = Session::new(Project::empty());
        s.add_workbook(crate::Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Data".into(),
            columns: vec![
                col("A", ColumnRole::X, vec![0.0, 1.0, 2.0, 3.0]),
                col("B", ColumnRole::Y, vec![1.0, 3.0, 2.0, 5.0]),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        let mut g = novaplot_plot::Graph::default();
        g.layers[0]
            .plots
            .push(novaplot_plot::Plot::new("Data", "A", "B", 0));
        s.add_graph(g);
        s.workbench_open(0, 0, 0, "Line").unwrap();
        s.workbench_try(request("Line")).unwrap();
        s
    }

    /// QOL-01: curve, band and residuals of a straight line, against values by hand:
    /// x̄ = 1.5, Sxx = 5, Sxy = 5.5, so B = 1.1, A = 1.1; residuals −0.1, 0.8, −1.3, 0.6;
    /// s² = RSS/dof = 2.7/2 = 1.35; the band half-width is t₀.₉₇₅(2)·√(s²(1/4 + (x − x̄)²/5))
    /// with t₀.₉₇₅(2) = 4.302653.
    #[test]
    fn curve_band_and_residuals_of_a_line() {
        let s = line_session();
        let w = s.fit_workbench.as_ref().unwrap();
        let mut trial = w.rows[0].clone();
        trial.request.band = crate::FitBand::Confidence;
        let c = fit_curve(&s.project, w.target, &trial, 3).unwrap();
        let close = |a: f64, b: f64, tol: f64| assert!((a - b).abs() < tol, "{a} vs {b}");
        assert_eq!(c.data_x, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(c.data_y, [1.0, 3.0, 2.0, 5.0]);
        for (r, e) in c.residuals.iter().zip([-0.1, 0.8, -1.3, 0.6]) {
            close(*r, e, 1e-9);
        }
        assert_eq!(c.x, [0.0, 1.5, 3.0]);
        for (y, e) in c.y.iter().zip([1.1, 2.75, 4.4]) {
            close(*y, e, 1e-9);
        }
        let t = 4.302_653;
        for (b, e) in c.band.iter().zip([0.945f64, 0.3375, 0.945]) {
            close(*b, t * e.sqrt(), 1e-5);
        }
        assert_eq!(w.curve(&s.project, 0).unwrap().x.len(), 500);
        assert!(w.curve(&s.project, 1).is_err());
    }

    /// QOL-01: the parameters as tab-separated text, with relative errors and statistics.
    #[test]
    fn parameters_as_text() {
        let s = line_session();
        let w = s.fit_workbench.as_ref().unwrap();
        let t = &w.rows[0];
        // SE(B) = √(s²/Sxx) = √0.27, relative error 100·√0.27/1.1 = 47.2377 %.
        assert!((t.parameters[1].std_error - 0.27f64.sqrt()).abs() < 1e-9);
        assert!((relative_error(1.1, 0.27f64.sqrt()) - 47.237_7).abs() < 1e-4);
        assert!(relative_error(0.0, 1.0).is_nan());
        let text = w.parameters_text(0).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1 + 2 + 7);
        assert_eq!(
            lines[0],
            "Parameter\tValue\tStandard Error\tRelative Error (%)"
        );
        let f = crate::fitting::fmt;
        let b = &t.parameters[1];
        assert_eq!(
            lines[2],
            format!(
                "B\t{}\t{}\t{}",
                f(b.value),
                f(b.std_error),
                f(relative_error(b.value, b.std_error))
            )
        );
        assert_eq!(lines[3], format!("R²\t{}", f(t.result.r_squared)));
        assert_eq!(lines[9], "Points\t4");
        assert!(w.parameters_text(3).is_err());
    }

    /// A try in the background adds its row when it arrives; the project is unchanged.
    #[test]
    fn tries_run_in_the_background() {
        let mut s = session();
        let before = s.project.clone();
        s.workbench_try_in_background(request("Gauss")).unwrap();
        let start = std::time::Instant::now();
        while s.fit_workbench.as_ref().unwrap().rows.is_empty() {
            assert!(start.elapsed().as_secs() < 20);
            s.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.project, before);
        assert_eq!(s.fit_workbench.as_ref().unwrap().current, Some(0));
    }

    // QOL-01 inputs

    /// Setting the request checks it and stores it without fitting; bad requests change
    /// nothing.
    #[test]
    fn set_request_validates_and_does_not_fit() {
        let mut s = session();
        let all = s.fit_workbench.as_ref().unwrap().points.clone().unwrap();
        assert!(all > 10);
        let mut r = request("Lorentz");
        r.x_range = Some((5.0, 2.0));
        s.workbench_set_request(r.clone()).unwrap();
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!(w.request, r);
        assert!(w.rows.is_empty(), "no fit");
        let d = s.fit_data(0, 0, 1, &r).unwrap();
        assert_eq!(w.points, Ok(d.x.len()));
        assert!(d.x.len() < all && d.x.iter().all(|x| (2.0..=5.0).contains(x)));

        for bad in [
            request("NoSuchFunction"),
            request("user:nothing"),
            FitRequest {
                x_range: Some((f64::NAN, 1.0)),
                ..request("Gauss")
            },
            FitRequest {
                x_range: Some((1e6, 2e6)),
                ..request("Gauss")
            },
            FitRequest {
                weights: FitWeighting::Instrumental("NoColumn".into()),
                ..request("Gauss")
            },
        ] {
            assert!(s.workbench_set_request(bad.clone()).is_err(), "{bad:?}");
            assert_eq!(s.fit_workbench.as_ref().unwrap().request, r);
        }
    }

    /// The model list is searched by name and category; polynomials map to degrees.
    #[test]
    fn models_are_found_by_name_and_category() {
        let p = Project::demo();
        let peaks = fit_models(&p, "peak");
        assert!(peaks.iter().any(|m| m.id == "Gauss"));
        assert!(peaks.iter().all(|m| m.category == "Peak Functions"
            || m.name.to_lowercase().contains("peak")
            || m.description.to_lowercase().contains("peak")));
        assert_eq!(fit_models(&p, "EXPDEC1")[0].id, "ExpDec1");
        assert_eq!(
            fit_models(&p, "").len(),
            functions().len() + NonparametricKind::ALL.len()
        );
        assert_eq!(
            fit_model(&p, "gauss").unwrap().formula,
            by_id("Gauss").unwrap().formula
        );
        for d in 1..=MAX_POLYNOMIAL_DEGREE {
            let id = polynomial_model(d).unwrap();
            assert!(by_id(id).is_some());
            assert_eq!(polynomial_degree(id), Some(d));
        }
        assert_eq!(polynomial_model(0), None);
        assert_eq!(polynomial_model(MAX_POLYNOMIAL_DEGREE + 1), None);
    }

    /// The view's X range is the drawn axis range; Stop cancels the running try and no row
    /// arrives.
    #[test]
    fn view_range_and_stop() {
        let mut s = session();
        let (lo, hi) = s.workbench_view_x_range().unwrap();
        let built = build_scene(&s.project.graphs[0], &s.project, &SceneOptions::default());
        assert_eq!((lo, hi), (built.layers[0].x.lo, built.layers[0].x.hi));

        s.workbench_set_auto_fit(true).unwrap();
        assert!(s.fit_workbench.as_ref().unwrap().auto_fit);
        let id = s.workbench_try_in_background(request("Gauss")).unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().running, Some(id));
        s.workbench_stop();
        assert_eq!(s.fit_workbench.as_ref().unwrap().running, None);
        let start = std::time::Instant::now();
        while !s.jobs.running().is_empty() {
            assert!(start.elapsed().as_secs() < 20);
            s.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(s.fit_workbench.as_ref().unwrap().rows.is_empty());

        // A try that ends is forgotten.
        s.workbench_try_in_background(request("Gauss")).unwrap();
        while s.fit_workbench.as_ref().unwrap().running.is_some() {
            assert!(start.elapsed().as_secs() < 40);
            s.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.fit_workbench.as_ref().unwrap().rows.len(), 1);
    }
}
