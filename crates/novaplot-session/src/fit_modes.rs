//! Fit modes beyond the single nonlinear fit of [`Session::fit_plot`]:
//!
//! Global and ODR fits take a library function or a user function of the project
//! (`user:<id>`, [`crate::user_functions`]).
//!
//! - **Global fit** (FIT-06, [`Session::global_fit_plots`]): one fit function fitted to
//!   several plots at once, each parameter shared by all datasets or local to each. Adds a
//!   report sheet `GlobalFit1` (one row per dataset, the shared values, the combined
//!   statistics and the F-test of shared against all-local), a curve sheet
//!   `GlobalFitCurve1` and a fitted-curve plot per dataset.
//! - **Errors in X and Y** (FIT-07, [`Session::odr_fit_plot`]): orthogonal distance
//!   regression with the plot's X error column; the result is converted to the usual
//!   [`FitResult`], so the report, curve sheet and curve plot are those of the single fit.
//! - **Surface fit** (FIT-10, [`Session::fit_surface`]): z = f(x, y) from XYZ columns or a
//!   contour/heatmap plot with the surface library; a report sheet `FitSurf1`, the fitted
//!   surface on a grid `FitSurfGrid1`, the residuals at the data points `FitSurfResid1` and
//!   optionally contour graphs of the fit and the residuals.
//!
//! Each is one undo step; errors leave the project unchanged.

use novaplot_analysis::fit::{
    CompiledFunction, FTest, FitOptions, FitResult, GlobalDataset, GlobalProblem, Model, OdrData,
    OdrModel, OdrOptions, OdrResult, ParamSpec, UserFunction, UserModel, Weights,
    compare_datasets_with_progress, fit_surface_with_progress, global_fit_with_progress,
    odr_with_progress,
};
use novaplot_analysis::library::{
    FitFunction, LibraryModel, SurfaceFunction, by_id, surface_by_id,
};
use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnRole};
use novaplot_plot::{Plot, PlotKind, PlotRole};

use crate::fitting::{
    FitExtras, FnDesc, GRAPH_ID_KEY, GRAPH_KEY, check_converged, check_points, checked_specs,
    checked_specs_named, column, curve_palette_index, fit_title, fmt, padded, parameters,
    report_columns,
};

/// Name of the curve of dataset `data` in a global fit of `function`:
/// `Gauss global fit of B`.
fn global_title(function: &str, data: &str) -> String {
    fit_title(&format!("{function} global"), data)
}
use crate::user_functions::{USER_PREFIX, user_function_id};
use crate::{
    FitData, FitOutcome, FitParameter, FitRequest, FitWeighting, OpResult, PlotRequest,
    PlotSelection, PlotTarget, Project, Session, XAssign, sheet_address,
};

/// Default number of grid nodes per axis of the fitted surface.
pub const SURFACE_GRID: usize = 50;

// ------------------------------------------------------------ Library or user function

/// The function of a fit: from the library or user-defined (`user:<id>`).
pub(crate) enum ModeFunction {
    /// A library function.
    Library(&'static FitFunction),
    /// A user function of the project.
    User {
        /// Its definition.
        def: Box<UserFunction>,
        /// The checked model.
        compiled: Box<CompiledFunction>,
        /// `user:<id>`.
        id: String,
    },
}

impl ModeFunction {
    /// Id as written to reports (`Gauss`, `user:decay`).
    fn id(&self) -> &str {
        match self {
            Self::Library(f) => f.id,
            Self::User { id, .. } => id,
        }
    }

    /// Parameter names in order.
    pub(crate) fn names(&self) -> Vec<&str> {
        match self {
            Self::Library(f) => f.param_names(),
            Self::User { def, .. } => def.param_names(),
        }
    }

    /// Formula without `y =`.
    fn formula(&self) -> &str {
        match self {
            Self::Library(f) => f.formula,
            Self::User { def, .. } => def.expression().0,
        }
    }

    /// Start values and bounds: automatic guesses from the data for a library function, the
    /// definition's for a user function.
    pub(crate) fn default_specs(&self, x: &[f64], y: &[f64]) -> Vec<ParamSpec> {
        match self {
            Self::Library(f) => f.default_specs(x, y),
            Self::User { def, .. } => def.specs(),
        }
    }

    /// Model values at the points `x` for parameters `p`.
    fn values(&self, x: &[f64], p: &[f64]) -> Vec<f64> {
        match self {
            Self::Library(f) => x.iter().map(|&x| f.eval(x, p)).collect(),
            Self::User { compiled, .. } => compiled.values(x, p),
        }
    }

    /// The model at the points `x`, for [`global_fit`].
    pub(crate) fn model<'a>(&'a self, x: &'a [f64]) -> Box<dyn Model + 'a> {
        match self {
            Self::Library(f) => Box::new(LibraryModel::new(f, x)),
            Self::User { compiled, .. } => Box::new(UserModel::new(compiled, x)),
        }
    }

    /// Report metadata that only user functions have.
    pub(crate) fn metadata(&self) -> Vec<(String, String)> {
        match self {
            Self::Library(_) => Vec::new(),
            Self::User { def, .. } => vec![("user function".into(), def.name.clone())],
        }
    }

    /// What the report and curve sheets of a single-plot fit need.
    pub(crate) fn desc(&self) -> FnDesc<'_> {
        FnDesc {
            id: self.id().to_owned(),
            formula: self.formula().to_owned(),
            names: self.names().into_iter().map(str::to_owned).collect(),
            curve: Box::new(|x, p| self.values(x, p)),
        }
    }
}

/// A user function as an [`OdrModel`]: exact parameter Jacobian by automatic
/// differentiation; the slope ∂f/∂x by ODR's central differences, as for library functions.
struct UserOdr<'a>(&'a CompiledFunction);

impl OdrModel for UserOdr<'_> {
    fn n_params(&self) -> usize {
        self.0.n_params()
    }

    fn eval(&self, x: &[f64], p: &[f64], out: &mut [f64]) {
        out.copy_from_slice(&self.0.values(x, p));
    }

    fn jacobian(&self, x: &[f64], p: &[f64], jac: &mut [f64]) -> bool {
        jac.copy_from_slice(&self.0.jacobian(x, p));
        true
    }
}

impl Session {
    /// The library function `id`, or the user function for `user:<id>` (checked).
    fn mode_function(&self, id: &str) -> OpResult<ModeFunction> {
        mode_function(&self.project, id)
    }
}

fn check_multimode_model(id: &str) -> OpResult<()> {
    if by_id(id).is_some_and(|f| f.single_only())
        || novaplot_analysis::fit::nonparametric::NonparametricKind::from_id(id).is_some()
    {
        return Err(format!("{id} is available in single-curve mode."));
    }
    Ok(())
}

/// The library function `id`, or the user function of `project` for `user:<id>` (checked).
pub(crate) fn mode_function(project: &Project, id: &str) -> OpResult<ModeFunction> {
    if let Some(uid) = user_function_id(id) {
        let def = project
            .user_functions
            .iter()
            .find(|f| f.id.eq_ignore_ascii_case(uid))
            .cloned()
            .ok_or_else(|| format!("There is no user fit function '{uid}'. Define it first."))?;
        let compiled = def
            .compile()
            .map_err(|e| format!("The fit function {} is not valid: {e}", def.name))?;
        return Ok(ModeFunction::User {
            id: format!("{USER_PREFIX}{}", def.id),
            def: Box::new(def),
            compiled: Box::new(compiled),
        });
    }
    by_id(id)
        .map(ModeFunction::Library)
        .ok_or_else(|| format!("There is no fit function '{id}'."))
}

/// The kind of fit of the fit workbench and the `fit_plot` MCP tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FitMode {
    /// One plot, errors in y only ([`Session::fit_plot`]).
    #[default]
    Single,
    /// Several plots with shared and local parameters ([`Session::global_fit_plots`]).
    Global,
    /// Errors in X and Y, orthogonal distance regression ([`Session::odr_fit_plot`]).
    Odr,
    /// Surface z = f(x, y) ([`Session::fit_surface`]).
    Surface,
}

impl FitMode {
    /// All modes in menu order.
    pub const ALL: [FitMode; 4] = [Self::Single, Self::Global, Self::Odr, Self::Surface];

    /// Identifier for scripts and AI clients: `single`, `global`, `odr`, `surface`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Global => "global",
            Self::Odr => "odr",
            Self::Surface => "surface",
        }
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single fit",
            Self::Global => "Global fit",
            Self::Odr => "Errors in X and Y (ODR)",
            Self::Surface => "Surface z = f(x, y)",
        }
    }

    /// The mode with identifier `id` (case-insensitive).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.id().eq_ignore_ascii_case(id))
    }
}

// ------------------------------------------------------------------------------ Global fit

/// What to fit globally (see [`Session::global_fit_plots`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlobalFitRequest {
    /// Library function id, or `user:<id>` for a user function.
    pub function: String,
    /// The plots as (layer, plot) of the graph; at least two.
    pub plots: Vec<(usize, usize)>,
    /// Per parameter: shared by all datasets (`true`) or local to each.
    pub shared: Vec<bool>,
    /// Start values and constraints per parameter (bounds and fixed values hold for every
    /// dataset; free local parameters start from each dataset's own guess); `None` =
    /// automatic guesses with the default bounds.
    pub params: Option<Vec<ParamSpec>>,
    /// Only fit points with x in this range.
    pub x_range: Option<(f64, f64)>,
}

/// One dataset of a [`GlobalFitOutcome`].
#[derive(Debug, Clone, PartialEq)]
pub struct GlobalDatasetResult {
    /// Plot name.
    pub name: String,
    /// The plot as (layer, plot).
    pub plot: (usize, usize),
    /// Parameter values (shared values repeated).
    pub values: Vec<f64>,
    /// Their standard errors.
    pub std_errors: Vec<f64>,
    /// Points used.
    pub n_used: usize,
    /// Weighted sum of squared residuals of this dataset.
    pub chi2: f64,
    /// R² of this dataset.
    pub r_squared: f64,
}

/// Result of [`Session::global_fit_plots`].
#[derive(Debug, Clone, PartialEq)]
pub struct GlobalFitOutcome {
    /// Library id of the function.
    pub function: String,
    /// Parameter names.
    pub names: Vec<String>,
    /// Per parameter: shared.
    pub shared: Vec<bool>,
    /// One entry per dataset.
    pub datasets: Vec<GlobalDatasetResult>,
    /// The combined fit (all datasets, combined parameter vector: shared first, then the
    /// local parameters of dataset 0, 1, …).
    pub result: FitResult,
    /// F-test of the shared fit against all parameters local; `None` if nothing is shared.
    pub comparison: Option<FTest>,
    /// Index of the report sheet.
    pub report_sheet: usize,
    /// Index of the curve sheet.
    pub curve_sheet: usize,
    /// Paths of the fitted-curve plots, one per dataset.
    pub curve_plots: Vec<ObjectPath>,
    /// Summary for the user.
    pub message: String,
    /// Index of the fit's record in [`Project::operations`](crate::Project::operations).
    pub record: usize,
}

impl Session {
    /// Fits one library or user function to several plots of graph `graph` at once, with each
    /// parameter shared by all datasets or local (see the module documentation). Adds the
    /// report sheet, the curve sheet and one fitted-curve plot per dataset (in the plot's
    /// layer) to the workbook of the first plot, as one undo step, with a record of the fit
    /// (operation `fit`, mode global) so it can be re-run. When parameters are shared
    /// the datasets are also fitted with all parameters local, and the report shows the
    /// extra-sum-of-squares F-test of the two.
    pub fn global_fit_plots(
        &mut self,
        graph: usize,
        request: &GlobalFitRequest,
    ) -> OpResult<GlobalFitOutcome> {
        self.project.assign_ids();
        let t = global_trial(&self.project, graph, request, &[], None)?;
        self.commit_global_fit(graph, request, t)
    }

    pub(crate) fn commit_global_fit(
        &mut self,
        graph: usize,
        request: &GlobalFitRequest,
        t: GlobalTrial,
    ) -> OpResult<GlobalFitOutcome> {
        let g = &self.project.graphs[graph];
        let options = crate::operations::FitOptions::global(g.doc.id, request);
        let mut counts: Vec<usize> = g.layers.iter().map(|l| l.plots.len()).collect();
        let inputs =
            crate::fitting::fit_inputs(&self.project, graph, &request.plots, &FitWeighting::None)?;
        let output = crate::operations::Output {
            columns: Vec::new(),
            sheets: vec![t.report, t.curve],
            message: t.message.clone(),
            warnings: Vec::new(),
        };
        let json = serde_json::to_value(&options).map_err(|e| e.to_string())?;
        let out = self.apply_output("fit", inputs, json, output)?;
        let curve_plots = request
            .plots
            .iter()
            .map(|&(l, _)| {
                counts[l] += 1;
                ObjectPath::parse(&format!("layer:{l}/plot:{}", counts[l] - 1))
            })
            .collect();
        Ok(GlobalFitOutcome {
            function: t.function,
            names: t.names,
            shared: request.shared.clone(),
            datasets: t.datasets,
            result: t.result,
            comparison: t.comparison,
            report_sheet: out.sheets[0],
            curve_sheet: out.sheets[1],
            curve_plots,
            message: t.message,
            record: out.record,
        })
    }
}

/// The sheet slot for new result sheets in the workbook of sheet `source` of `project`: (book
/// name, first free number k for which no `prefixes[i]k` exists, insert position).
fn result_slot(
    project: &Project,
    source: &str,
    prefixes: &[&str],
) -> OpResult<(String, usize, usize)> {
    let book = project
        .source_index(source)
        .ok_or_else(|| format!("The worksheet {source} is missing."))?;
    let book_name = project.workbooks[book].book_name().to_owned();
    let sheets = project.sheets_of(book);
    let taken: Vec<String> = sheets
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let k = (1..)
        .find(|k| prefixes.iter().all(|p| !taken.contains(&format!("{p}{k}"))))
        .expect("a free number");
    let at = sheets.iter().max().map_or(0, |m| m + 1);
    Ok((book_name, k, at))
}

/// A global fit computed but not added to the project ([`global_trial`]).
pub(crate) struct GlobalTrial {
    /// Function id.
    pub function: String,
    /// Parameter names.
    pub names: Vec<String>,
    /// One entry per dataset.
    pub datasets: Vec<GlobalDatasetResult>,
    /// The combined fit.
    pub result: FitResult,
    /// F-test of shared against all-local.
    pub comparison: Option<FTest>,
    /// The report sheet `GlobalFit<k>`.
    pub report: crate::Workbook,
    /// The curve sheet `GlobalFitCurve<k>`.
    pub curve: crate::Workbook,
    /// Summary for the user.
    pub message: String,
}

/// The fitted-curve plots of a global fit of `function` to `plots` (layer, plot) of graph
/// `graph` of `project`, one per dataset, drawing column pairs of the curve sheet `curve`
/// (named `curve_name`): (layer, plot) to append to that layer.
pub(crate) fn global_curve_plots(
    project: &Project,
    graph: usize,
    plots: &[(usize, usize)],
    curve: &crate::Workbook,
    curve_name: &str,
    function: &str,
) -> Vec<(usize, Plot)> {
    let g = &project.graphs[graph];
    let mut new_plots: Vec<(usize, Plot)> = Vec::new();
    let mut counts: Vec<usize> = g.layers.iter().map(|l| l.plots.len()).collect();
    for (i, &(l, data)) in plots.iter().enumerate() {
        let name = g.layers[l].plots[data].display_name(project);
        let short = |c: usize| {
            curve
                .columns
                .get(c)
                .map(|c| c.meta.short_name.clone())
                .unwrap_or_default()
        };
        let index = counts[l];
        counts[l] += 1;
        // Avoid the colours of the layer and of the curves added before.
        let mut layer: Vec<Plot> = g.layers[l].plots.clone();
        layer.extend(
            new_plots
                .iter()
                .filter(|(k, _)| *k == l)
                .map(|(_, p)| p.clone()),
        );
        let color = curve_palette_index(&layer, data, index);
        let mut p = Plot::new(curve_name, &short(2 * i), &short(2 * i + 1), color)
            .with_kind(PlotKind::Line);
        p.name = global_title(function, &name);
        p.line.width = 2.0;
        new_plots.push((l, p));
    }
    new_plots
}

/// The global fit of `request` to plots of graph `graph` of `project`, without changing it
/// ([`Session::global_fit_plots`]); the free shared parameters start at `starts` if it has one
/// value per parameter (a re-run of a recorded fit).
pub(crate) fn global_trial(
    project: &Project,
    graph: usize,
    request: &GlobalFitRequest,
    starts: &[f64],
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<GlobalTrial> {
    check_multimode_model(&request.function)?;
    let f = mode_function(project, &request.function)?;
    let fid = f.id();
    if request.plots.len() < 2 {
        return Err("A global fit needs at least two plots.".into());
    }
    let param_names = f.names();
    if request.shared.len() != param_names.len() {
        return Err(format!(
            "{fid} has {} parameters ({}), but 'shared' has {} entries.",
            param_names.len(),
            param_names.join(", "),
            request.shared.len()
        ));
    }
    let only_range = FitRequest {
        x_range: request.x_range,
        ..FitRequest::default()
    };
    let mut data = Vec::new();
    let mut specs = Vec::new();
    for &(l, p) in &request.plots {
        let d = crate::fitting::fit_data_of(project, graph, l, p, &only_range)?;
        let guess = f.default_specs(&d.x, &d.y);
        let mut s = match &request.params {
            Some(given) => {
                let mut s = checked_specs_named(fid, &param_names, Some(given), Vec::new)?;
                for (j, spec) in s.iter_mut().enumerate() {
                    if !request.shared[j] && !spec.fixed {
                        spec.initial = guess[j].initial;
                    }
                }
                s
            }
            None => guess,
        };
        if starts.len() == s.len() {
            let fitted = crate::fitting::with_starts(s.clone(), starts);
            for (j, spec) in s.iter_mut().enumerate() {
                if request.shared[j] {
                    *spec = fitted[j];
                }
            }
        }
        check_points(fid, &d.x, &s)?;
        data.push(d);
        specs.push(s);
    }
    let models: Vec<Box<dyn Model + '_>> = data.iter().map(|d| f.model(&d.x)).collect();
    let weights = Weights::None;
    let sets: Vec<GlobalDataset> = models
        .iter()
        .zip(&data)
        .map(|(m, d)| GlobalDataset {
            model: m.as_ref(),
            y: &d.y,
            weights: &weights,
        })
        .collect();
    let opts = FitOptions::default();
    let failed = |e: String| format!("The global fit failed: {e}.");
    let (fit, comparison) = if request.shared.iter().any(|&s| s) {
        let c = compare_datasets_with_progress(&sets, &specs, &request.shared, &opts, progress)
            .map_err(|e| failed(e.to_string()))?;
        (c.shared, Some(c.test))
    } else {
        let problem = GlobalProblem::shared(&specs, &request.shared);
        let r = global_fit_with_progress(&sets, &problem, &opts, progress)
            .map_err(|e| failed(e.to_string()))?;
        (r, None)
    };
    check_converged(&fit.combined)?;

    let g = &project.graphs[graph];
    let graph_name = g.name.clone();
    let graph_id = g.doc.id.to_string();
    let plots: Vec<&Plot> = request
        .plots
        .iter()
        .map(|&(l, p)| &g.layers[l].plots[p])
        .collect();
    let names: Vec<String> = plots.iter().map(|p| p.display_name(project)).collect();
    let source = plots[0].source.clone();
    let (book_name, k, _) = result_slot(project, &source, &["GlobalFit", "GlobalFitCurve"])?;
    let report_name = sheet_address(&book_name, &format!("GlobalFit{k}"));
    let curve_name = sheet_address(&book_name, &format!("GlobalFitCurve{k}"));
    let (l0, p0) = request.plots[0];
    let source_desc = format!(
        "Global fit of {} plots: {} (graph {graph_name}, layer:{l0}/plot:{p0})",
        names.len(),
        names.join(", ")
    );
    let pnames: Vec<String> = param_names.iter().map(|s| (*s).to_owned()).collect();
    let datasets: Vec<GlobalDatasetResult> = fit
        .datasets
        .iter()
        .zip(&names)
        .zip(&request.plots)
        .map(|((d, name), &plot)| GlobalDatasetResult {
            name: name.clone(),
            plot,
            values: d.params.clone(),
            std_errors: d.std_errors.clone(),
            n_used: d.n_used,
            chi2: d.chi2,
            r_squared: d.r_squared,
        })
        .collect();

    let mut report = crate::empty_workbook(&report_name);
    report.columns = global_report_columns(
        &pnames,
        &request.shared,
        &datasets,
        &fit.combined,
        comparison.as_ref(),
    );
    report.metadata = vec![
        ("function".into(), fid.into()),
        ("formula".into(), format!("y = {}", f.formula())),
        ("source".into(), source_desc.clone()),
        (GRAPH_KEY.into(), graph_name.clone()),
        (GRAPH_ID_KEY.into(), graph_id.clone()),
        ("method".into(), "global fit".into()),
        ("shared".into(), shared_list(&pnames, &request.shared)),
        ("status".into(), fit.combined.status.to_string()),
    ];
    report.metadata.extend(f.metadata());
    if let Some((a, b)) = request.x_range {
        report
            .metadata
            .push(("x range".into(), format!("{a} … {b}")));
    }
    let mut curve = crate::empty_workbook(&curve_name);
    let mut cols = Vec::new();
    for (d, (data, name)) in datasets.iter().zip(data.iter().zip(&names)) {
        let (gx, gy) = curve_grid(&f, data, &d.values);
        let (xu, yu) = crate::fit_results::plot_units_of(project, graph, d.plot.0, d.plot.1);
        let c = cols.len();
        cols.push(column(
            c,
            &format!("X ({name})"),
            ColumnRole::X,
            Column::from_f64(gx),
        ));
        cols.push(column(
            c + 1,
            &format!("Fit ({name})"),
            ColumnRole::Y,
            Column::from_f64(gy),
        ));
        cols[c].meta.units = xu;
        cols[c + 1].meta.units = yu;
        cols[c + 1].meta.comments = global_title(fid, name);
    }
    curve.columns = cols;
    curve.metadata = vec![
        ("function".into(), fid.into()),
        ("source".into(), source_desc),
        (GRAPH_KEY.into(), graph_name),
        (GRAPH_ID_KEY.into(), graph_id),
    ];

    let message = format!(
        "Global fit of {fid} to {} plots: {}; reduced χ² = {}{}. Report in {report_name}.",
        names.len(),
        shared_values(&pnames, &request.shared, &datasets),
        fmt(fit.combined.reduced_chi2),
        comparison.as_ref().map_or_else(String::new, |t| format!(
            "; shared vs. local: F = {}, p = {}",
            fmt(t.f),
            fmt(t.p_value)
        )),
    );
    Ok(GlobalTrial {
        function: fid.into(),
        names: pnames,
        datasets,
        result: fit.combined,
        comparison,
        report,
        curve,
        message,
    })
}

/// `xc, w` (the shared parameter names), or `none`.
fn shared_list(names: &[String], shared: &[bool]) -> String {
    let v: Vec<&str> = names
        .iter()
        .zip(shared)
        .filter(|(_, s)| **s)
        .map(|(n, _)| n.as_str())
        .collect();
    if v.is_empty() {
        "none".into()
    } else {
        v.join(", ")
    }
}

/// `xc = 1.5 ± 0.01 (shared)` for the shared parameters, or `all parameters local`.
fn shared_values(names: &[String], shared: &[bool], d: &[GlobalDatasetResult]) -> String {
    let v: Vec<String> = (0..names.len())
        .filter(|&j| shared[j])
        .map(|j| {
            format!(
                "{} = {} ± {} (shared)",
                names[j],
                fmt(d[0].values[j]),
                fmt(d[0].std_errors[j])
            )
        })
        .collect();
    if v.is_empty() {
        "all parameters local".into()
    } else {
        v.join(", ")
    }
}

/// The fitted curve of `f` with parameters `p` on [`CURVE_POINTS`](crate::CURVE_POINTS)
/// points over the x range of `data`.
fn curve_grid(f: &ModeFunction, data: &FitData, p: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = crate::CURVE_POINTS;
    let lo = data.x.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = data.x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let gx: Vec<f64> = (0..n)
        .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
        .collect();
    let gy = f.values(&gx, p);
    (gx, gy)
}

/// Report columns of a global fit: Dataset, per parameter value and error, N, χ², R²; then a
/// Statistic/Value block with the shared values, the combined statistics and the F-test.
fn global_report_columns(
    names: &[String],
    shared: &[bool],
    d: &[GlobalDatasetResult],
    r: &FitResult,
    test: Option<&FTest>,
) -> Vec<Column> {
    let mut stats: Vec<(String, f64)> = Vec::new();
    for (j, name) in names.iter().enumerate().filter(|(j, _)| shared[*j]) {
        stats.push((format!("{name} (shared)"), d[0].values[j]));
        stats.push((format!("{name} (shared) Error"), d[0].std_errors[j]));
    }
    stats.extend([
        ("Number of Points".into(), r.n_used as f64),
        ("Degrees of Freedom".into(), r.dof as f64),
        ("Reduced Chi-Sqr".into(), r.reduced_chi2),
        ("Residual Sum of Squares".into(), r.rss),
        ("R-Square (COD)".into(), r.r_squared),
        ("AIC".into(), r.aic),
        ("BIC".into(), r.bic),
        ("Iterations".into(), r.iterations as f64),
    ]);
    if let Some(t) = test {
        stats.extend([
            ("F (shared vs. local)".into(), t.f),
            ("F numerator DOF".into(), t.df_num as f64),
            ("F denominator DOF".into(), t.df_den as f64),
            ("Prob>F".into(), t.p_value),
        ]);
    }
    let n = d.len().max(stats.len());
    let num = |v: Vec<f64>| Column::from_f64(padded(v, n));
    let mut labels: Vec<String> = d.iter().map(|d| d.name.clone()).collect();
    labels.resize(n, String::new());
    let mut cols = vec![column(
        0,
        "Dataset",
        ColumnRole::Label,
        Column::from_text(labels),
    )];
    for (j, name) in names.iter().enumerate() {
        let c = cols.len();
        let tag = if shared[j] { " (shared)" } else { "" };
        cols.push(column(
            c,
            &format!("{name}{tag}"),
            ColumnRole::Y,
            num(d.iter().map(|d| d.values[j]).collect()),
        ));
        cols.push(column(
            c + 1,
            &format!("{name} Error"),
            ColumnRole::YErr,
            num(d.iter().map(|d| d.std_errors[j]).collect()),
        ));
    }
    let c = cols.len();
    cols.push(column(
        c,
        "N",
        ColumnRole::Y,
        num(d.iter().map(|d| d.n_used as f64).collect()),
    ));
    cols.push(column(
        c + 1,
        "Chi-Sqr",
        ColumnRole::Y,
        num(d.iter().map(|d| d.chi2).collect()),
    ));
    cols.push(column(
        c + 2,
        "R-Square",
        ColumnRole::Y,
        num(d.iter().map(|d| d.r_squared).collect()),
    ));
    let mut stat_names: Vec<String> = stats.iter().map(|(s, _)| s.clone()).collect();
    stat_names.resize(n, String::new());
    cols.push(column(
        c + 3,
        "Statistic",
        ColumnRole::Label,
        Column::from_text(stat_names),
    ));
    cols.push(column(
        c + 4,
        "Statistic Value",
        ColumnRole::Y,
        num(stats.iter().map(|(_, v)| *v).collect()),
    ));
    cols
}

// ------------------------------------------------------------------------------------ ODR

impl Session {
    /// Fits a library or user function to plot `plot` with errors in X and Y by orthogonal distance
    /// regression (ODRPACK's method, [`novaplot_analysis::fit::odr`]). σx comes from
    /// `x_error` (a column of the plot's worksheet) or else the plot's X error column (Plot
    /// Setup, role X error); σy from the instrumental weighting column of `request` or else
    /// the plot's Y error column, all 1 if neither is set. Writes the report, curve sheet
    /// and curve plot of [`Session::fit_plot`] (one undo step); the report notes the method
    /// and the error columns. Statistics: χ² is the ODR sum S of weighted x and y
    /// corrections; RSS, R² and the residuals refer to y − f(x) at the observed x.
    pub fn odr_fit_plot(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
        x_error: Option<&str>,
    ) -> OpResult<FitOutcome> {
        self.prepare_odr_fit(graph, layer, plot, request, x_error, None)?(self)
    }

    /// Solves the orthogonal regression and returns how to keep it on the owner's thread.
    pub(crate) fn prepare_odr_fit(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
        x_error: Option<&str>,
        progress: Option<&novaplot_analysis::Progress<'_>>,
    ) -> OpResult<impl FnOnce(&mut Session) -> OpResult<FitOutcome> + use<>> {
        let id = self.graph(graph)?.doc.id;
        check_multimode_model(&request.function)?;
        if request.center_scale || request.smoothing.is_some() {
            return Err(
                "Centering and scaling or smoothing are available in single-curve mode.".into(),
            );
        }
        let f = self.mode_function(&request.function)?;
        let p = self
            .graph(graph)?
            .layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| format!("Graph {graph} has no plot layer:{layer}/plot:{plot}."))?;
        let values = |sheet: &str, c: &str| {
            self.project
                .source_values(sheet, c)
                .ok_or_else(|| format!("Worksheet {sheet} has no column '{c}'."))
        };
        let (sx_sheet, sx_col) = match x_error {
            Some(c) => (p.source.clone(), c.to_owned()),
            None => p
                .data_ref(PlotRole::XError)
                .map(|(s, c)| (s.to_owned(), c.to_owned()))
                .ok_or(
                    "A fit with errors in X and Y needs an X error column: assign one in Plot Setup (role X error).",
                )?,
        };
        let sy_ref = match &request.weights {
            FitWeighting::Instrumental(c) => Some((p.source.clone(), c.clone())),
            FitWeighting::None => p
                .data_ref(PlotRole::YError)
                .map(|(s, c)| (s.to_owned(), c.to_owned())),
        };
        let xs = values(p.x_sheet(), &p.x_column)?;
        let ys = values(&p.source, &p.y_column)?;
        let sx_all = values(&sx_sheet, &sx_col)?;
        let sy_all = sy_ref.as_ref().map(|(s, c)| values(s, c)).transpose()?;
        let (lo, hi) = match request.x_range {
            Some((a, b)) => (a.min(b), a.max(b)),
            None => (f64::NEG_INFINITY, f64::INFINITY),
        };
        let (mut x, mut y, mut sx, mut sy) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (i, (&xv, &yv)) in xs.iter().zip(&ys).enumerate() {
            let ex = sx_all.get(i).copied().unwrap_or(f64::NAN);
            let ey = sy_all
                .as_ref()
                .map_or(1.0, |s| s.get(i).copied().unwrap_or(f64::NAN));
            if !(xv.is_finite() && yv.is_finite() && ex.is_finite() && ey.is_finite())
                || xv < lo
                || xv > hi
            {
                continue;
            }
            if ex < 0.0 {
                return Err(format!(
                    "Row {} of the X error column '{sx_col}' is {ex}; σx must not be negative.",
                    i + 1
                ));
            }
            if ey <= 0.0 {
                return Err(format!(
                    "Row {} of the Y error column is {ey}; σy must be positive (mask the row to skip it).",
                    i + 1
                ));
            }
            x.push(xv);
            y.push(yv);
            sx.push(ex);
            sy.push(ey);
        }
        let specs = checked_specs_named(f.id(), &f.names(), request.params.as_deref(), || {
            f.default_specs(&x, &y)
        })?;
        check_points(f.id(), &x, &specs)?;
        let data = OdrData {
            x: &x,
            y: &y,
            sigma_x: Some(&sx),
            sigma_y: sy_all.is_some().then_some(sy.as_slice()),
        };
        let opts = OdrOptions::default();
        let r = match &f {
            ModeFunction::Library(lib) => odr_with_progress(*lib, &data, &specs, &opts, progress),
            ModeFunction::User { compiled, .. } => {
                odr_with_progress(&UserOdr(compiled), &data, &specs, &opts, progress)
            }
        }
        .map_err(|e| format!("The fit failed: {e}."))?;
        let fitted = f.values(&x, &r.params);
        let r = odr_result_from(fitted, &y, r);
        check_converged(&r)?;
        let mut metadata = vec![
            (
                "method".into(),
                "orthogonal distance regression (errors in X and Y)".into(),
            ),
            ("x error".into(), format!("column {sx_col}")),
        ];
        if let Some((_, c)) = &sy_ref {
            metadata.push(("y error".into(), format!("column {c}")));
        }
        metadata.extend(f.metadata());
        let fit_data = FitData {
            x,
            y,
            sigma: sy_all.is_some().then_some(sy),
            indices: Vec::new(),
        };
        let request = request.clone();
        Ok(move |s: &mut Session| {
            s.add_fit_sheets_desc(
                s.project
                    .graph_pos(id)
                    .ok_or("The graph of the fit is gone.")?,
                layer,
                plot,
                &f.desc(),
                &fit_data,
                r,
                &request,
                &FitExtras {
                    label: Some("Fit with errors in X and Y"),
                    prefix: "ODR: ",
                    metadata,
                    ..FitExtras::default()
                },
            )
        })
    }
}

/// The [`FitResult`] of an ODR fit of `f` to (`x`, `y`): parameters, errors, covariance,
/// χ² (the ODR sum S), dof and status as computed by ODR; residuals y − f(x) at the
/// observed x with their RSS and unweighted R². AIC and BIC use S and count
/// K = estimated parameters + 1.
pub fn odr_fit_result(f: &FitFunction, x: &[f64], y: &[f64], r: OdrResult) -> FitResult {
    let fitted = x.iter().map(|&x| f.eval(x, &r.params)).collect();
    odr_result_from(fitted, y, r)
}

/// [`odr_fit_result`] with the model values `fitted` at the observed x.
fn odr_result_from(fitted: Vec<f64>, y: &[f64], r: OdrResult) -> FitResult {
    let residuals: Vec<f64> = fitted.iter().zip(y).map(|(&f, &y)| y - f).collect();
    let n = r.n_used;
    let nf = n as f64;
    let rss: f64 = residuals.iter().map(|e| e * e).sum();
    let mean = y.iter().sum::<f64>() / nf;
    let tss: f64 = y.iter().map(|y| (y - mean).powi(2)).sum();
    let r_squared = 1.0 - rss / tss;
    let adj_r_squared = 1.0 - (1.0 - r_squared) * (nf - 1.0) / r.dof as f64;
    let estimated = (0..r.params.len())
        .filter(|&j| !r.fixed[j] && !r.at_bound[j])
        .count();
    let k = (estimated + 1) as f64;
    let log_term = nf * (r.chi2 / nf).ln();
    let aic = log_term + 2.0 * k;
    let aicc = if nf - k - 1.0 > 0.0 {
        aic + 2.0 * k * (k + 1.0) / (nf - k - 1.0)
    } else {
        f64::NAN
    };
    let np = r.params.len();
    FitResult {
        params: r.params,
        std_errors: r.std_errors,
        covariance: r.covariance,
        leverage: vec![],
        studentised: vec![],
        correlation: r.correlation,
        chi2: r.chi2,
        reduced_chi2: r.reduced_chi2,
        dof: r.dof,
        r_squared,
        adj_r_squared,
        rss,
        aic,
        aicc,
        bic: log_term + k * nf.ln(),
        residuals,
        iterations: r.iterations,
        evaluations: r.evaluations,
        status: r.status,
        fixed: r.fixed,
        at_bound: r.at_bound,
        n_used: n,
        rank: r.rank,
        dependent: vec![false; np],
        noise_variance: r.noise_variance,
        robust_weights: Vec::new(),
        robust_iterations: 0,
        robust_converged: true,
    }
}

// -------------------------------------------------------------------------------- Surface

/// Where the XYZ data of a surface fit comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceSource {
    /// Column `z` of sheet `book`, with the nearest X and Y columns to its left.
    Columns {
        /// Sheet index.
        book: usize,
        /// Z column index.
        z: usize,
    },
    /// A contour, heatmap or image plot (its X, Y and Z columns).
    Plot {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index.
        plot: usize,
    },
}

/// What to fit to a surface (see [`Session::fit_surface`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceFitRequest {
    /// Surface function id, e.g. `"Gauss2D"` (case-insensitive).
    pub function: String,
    /// Start values and constraints; `None` = automatic guesses with default bounds.
    pub params: Option<Vec<ParamSpec>>,
    /// Grid nodes per axis of the fitted surface (0 = [`SURFACE_GRID`]).
    pub grid: usize,
    /// Also add contour graphs of the fit and of the residuals.
    pub contour: bool,
}

/// The finite XYZ points of a surface fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceData {
    /// Sheet the points come from.
    pub book: usize,
    /// Display names of the X, Y and Z columns.
    pub names: [String; 3],
    /// Units of the X, Y and Z columns.
    pub units: [String; 3],
    /// X values.
    pub x: Vec<f64>,
    /// Y values.
    pub y: Vec<f64>,
    /// Z values.
    pub z: Vec<f64>,
}

/// Result of [`Session::fit_surface`].
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceFitOutcome {
    /// Index of the surface fit operation record.
    pub record: usize,
    /// Id of the surface function.
    pub function: String,
    /// Its formula.
    pub formula: String,
    /// Parameters with errors and confidence limits.
    pub parameters: Vec<FitParameter>,
    /// The full engine result.
    pub result: FitResult,
    /// Root mean square error.
    pub rmse: f64,
    /// Index of the report sheet.
    pub report_sheet: usize,
    /// Index of the fitted-surface sheet (XYZ long form, `grid × grid` rows).
    pub surface_sheet: usize,
    /// Index of the residual sheet (x, y, residual at the data points).
    pub residual_sheet: usize,
    /// Graphs of the fit and the residuals, if asked for.
    pub graphs: Vec<usize>,
    /// Summary for the user.
    pub message: String,
}

impl Session {
    /// The finite (x, y, z) points of a surface fit from the given source.
    pub fn surface_fit_data(&self, source: &SurfaceSource) -> OpResult<SurfaceData> {
        surface_data(&self.project, source)
    }

    /// Fits the XYZ data and records the report, fitted grid, residuals and optional contours
    /// as one undo step. The record recalculates the three sheets together.
    pub fn fit_surface(
        &mut self,
        source: &SurfaceSource,
        request: &SurfaceFitRequest,
    ) -> OpResult<SurfaceFitOutcome> {
        self.project.assign_ids();
        let trial = surface_trial(&self.project, source, request, &[], None)?;
        let (inputs, options) = surface_options(&self.project, source, request)?;
        self.commit_surface_fit(inputs, options, trial)
    }

    pub(crate) fn commit_surface_fit(
        &mut self,
        inputs: crate::operations::Inputs,
        options: crate::operations::FitOptions,
        trial: SurfaceTrial,
    ) -> OpResult<SurfaceFitOutcome> {
        let first_graph = self.project.graphs.len();
        let json = serde_json::to_value(options).map_err(|e| e.to_string())?;
        let out = self.apply_output("fit", inputs, json, trial.output)?;
        Ok(SurfaceFitOutcome {
            function: trial.function.id.into(),
            formula: trial.function.formula.into(),
            parameters: trial.parameters,
            result: trial.result,
            rmse: trial.rmse,
            report_sheet: out.sheets[0],
            surface_sheet: out.sheets[1],
            residual_sheet: out.sheets[2],
            graphs: (first_graph..self.project.graphs.len()).collect(),
            message: out.message,
            record: out.record,
        })
    }
}

/// Operation inputs track Z first, followed by Y, and X when it belongs to the same sheet.
pub(crate) fn surface_options(
    project: &Project,
    source: &SurfaceSource,
    request: &SurfaceFitRequest,
) -> OpResult<(crate::operations::Inputs, crate::operations::FitOptions)> {
    let mut options = crate::operations::FitOptions {
        mode: crate::operations::FitKind::Surface,
        function: request.function.clone(),
        params: request.params.iter().flatten().map(|&s| s.into()).collect(),
        grid: request.grid.min(1000) as i64,
        contour: request.contour,
        ..Default::default()
    };
    let inputs = match *source {
        SurfaceSource::Columns { book, z } => {
            let wb = project
                .workbooks
                .get(book)
                .ok_or("The surface worksheet no longer exists.")?;
            let col = wb.columns.get(z).ok_or("The Z column no longer exists.")?;
            options.z_column = col.meta.short_name.clone();
            let left = |role| {
                wb.columns[..z]
                    .iter()
                    .rev()
                    .find(|c| c.meta.role == role)
                    .map(|c| c.meta.short_name.clone())
                    .ok_or("A surface fit needs X and Y columns to the left of Z.")
            };
            crate::operations::Inputs {
                sheet: wb.doc.id,
                columns: vec![options.z_column.clone(), left(ColumnRole::Y)?],
                x: Some(left(ColumnRole::X)?),
                range: None,
            }
        }
        SurfaceSource::Plot { graph, layer, plot } => {
            let mut input =
                crate::fitting::fit_inputs(project, graph, &[(layer, plot)], &FitWeighting::None)?;
            let g = &project.graphs[graph];
            options.graph = Some(g.doc.id);
            options.plots = vec![[layer, plot]];
            input
                .columns
                .insert(0, g.layers[layer].plots[plot].z_column.clone());
            input
        }
    };
    Ok((inputs, options))
}

pub(crate) fn surface_data(project: &Project, source: &SurfaceSource) -> OpResult<SurfaceData> {
    let (book, cx, cy, cz, xs) = match *source {
        SurfaceSource::Columns { book, z } => {
            let wb = project
                .workbooks
                .get(book)
                .ok_or("The surface worksheet no longer exists.")?;
            let zc = wb
                .columns
                .get(z)
                .ok_or_else(|| format!("{} has no column {}.", wb.name, z + 1))?;
            let left = |role: ColumnRole| (0..z).rev().find(|&c| wb.columns[c].meta.role == role);
            let (Some(x), Some(y)) = (left(ColumnRole::X), left(ColumnRole::Y)) else {
                return Err(format!(
                    "Column {} needs an X and a Y column to its left: set the designations X, Y and Z.",
                    zc.meta.display_name()
                ));
            };
            (book, x, y, z, None)
        }
        SurfaceSource::Plot { graph, layer, plot } => {
            let p = project
                .graphs
                .get(graph)
                .ok_or("The surface graph no longer exists.")?
                .layers
                .get(layer)
                .and_then(|l| l.plots.get(plot))
                .ok_or_else(|| format!("Graph {graph} has no plot layer:{layer}/plot:{plot}."))?;
            if !p.kind.is_field() || p.z_column.is_empty() {
                return Err(format!(
                    "A surface fit needs a contour, heatmap or image plot with a Z column, not {}.",
                    p.kind.label()
                ));
            }
            let book = project
                .source_index(&p.source)
                .ok_or_else(|| format!("The worksheet {} is missing.", p.source))?;
            let wb = &project.workbooks[book];
            let idx = |n: &str| {
                wb.columns
                    .iter()
                    .position(|c| c.meta.short_name == n)
                    .ok_or_else(|| format!("Worksheet {} has no column '{n}'.", wb.name))
            };
            let xs = project
                .source_values(p.x_sheet(), &p.x_column)
                .ok_or_else(|| format!("The X column '{}' is missing.", p.x_column))?;
            let x = if p.x_source.is_empty() {
                idx(&p.x_column)?
            } else {
                0
            };
            (book, x, idx(&p.y_column)?, idx(&p.z_column)?, Some(xs))
        }
    };
    let wb = &project.workbooks[book];
    let vals = |c: usize| wb.columns[c].analysis_values();
    let xs = xs.unwrap_or_else(|| vals(cx));
    let (ys, zs) = (vals(cy), vals(cz));
    let mut d = SurfaceData {
        book,
        names: [cx, cy, cz].map(|c| wb.columns[c].meta.display_name().to_owned()),
        units: [cx, cy, cz].map(|c| wb.columns[c].meta.units.clone()),
        ..SurfaceData::default()
    };
    for ((&x, &y), &z) in xs.iter().zip(&ys).zip(&zs) {
        if x.is_finite() && y.is_finite() && z.is_finite() {
            d.x.push(x);
            d.y.push(y);
            d.z.push(z);
        }
    }
    Ok(d)
}

pub(crate) struct SurfaceTrial {
    function: &'static SurfaceFunction,
    parameters: Vec<FitParameter>,
    result: FitResult,
    rmse: f64,
    pub(crate) output: crate::operations::Output,
}

pub(crate) fn surface_trial(
    project: &Project,
    source: &SurfaceSource,
    request: &SurfaceFitRequest,
    starts: &[f64],
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<SurfaceTrial> {
    let f: &SurfaceFunction = surface_by_id(&request.function)
        .ok_or_else(|| format!("There is no surface function '{}'.", request.function))?;
    let d = surface_data(project, source)?;
    let specs = checked_specs(f.id, f.params, request.params.as_deref(), || {
        f.default_specs(&d.x, &d.y, &d.z)
    })?;
    let specs = crate::fitting::with_starts(specs, starts);
    let free = specs.iter().filter(|s| !s.fixed).count();
    if d.x.len() <= free {
        return Err(format!(
            "{} usable points are not enough to fit {free} free parameters of {}.",
            d.x.len(),
            f.id
        ));
    }
    let sf = fit_surface_with_progress(
        f,
        (&d.x, &d.y, &d.z),
        &Weights::None,
        &specs,
        &FitOptions::default(),
        progress,
    )
    .map_err(|e| format!("The fit failed: {e}."))?;
    check_converged(&sf.result)?;
    let n = if request.grid == 0 {
        SURFACE_GRID
    } else {
        request.grid.clamp(2, 1000)
    };
    let grid = sf.grid(f, n, n);
    let r = sf.result.clone();
    let parameters = parameters(f.params, &r);
    let rmse = r.reduced_chi2.sqrt();

    let source_name = project.workbooks[d.book].name.clone();
    let (book_name, k, _) = result_slot(
        project,
        &source_name,
        &["FitSurf", "FitSurfGrid", "FitSurfResid"],
    )?;
    let report_name = sheet_address(&book_name, &format!("FitSurf{k}"));
    let grid_name = sheet_address(&book_name, &format!("FitSurfGrid{k}"));
    let resid_name = sheet_address(&book_name, &format!("FitSurfResid{k}"));
    let [nx, ny, nz] = &d.names;
    let source_desc = format!("{source_name}: x = {nx}, y = {ny}, z = {nz}");
    let meta = |extra: Vec<(String, String)>| {
        let mut m = vec![
            ("function".to_owned(), f.id.to_owned()),
            ("source".to_owned(), source_desc.clone()),
            ("method".to_owned(), "surface fit".to_owned()),
        ];
        m.extend(extra);
        m
    };
    let mut report = crate::empty_workbook(&report_name);
    report.columns = report_columns(&parameters, &r, rmse);
    report.metadata = meta(vec![
        ("formula".into(), format!("z = {}", f.formula)),
        ("status".into(), r.status.to_string()),
    ]);
    let xyz = |x: Vec<f64>, y: Vec<f64>, z: Vec<f64>, zname: &str| {
        let mut cols = vec![
            column(0, nx, ColumnRole::X, Column::from_f64(x)),
            column(1, ny, ColumnRole::Y, Column::from_f64(y)),
            column(2, zname, ColumnRole::Z, Column::from_f64(z)),
        ];
        for (c, unit) in cols.iter_mut().zip(&d.units) {
            c.meta.units = unit.clone();
        }
        cols[2].meta.comments = if zname == "Fit" {
            fit_title(f.id, nz)
        } else {
            format!("Residuals of {nz} (data − fit)")
        };
        cols
    };
    let (gnx, gny) = (grid.x.len(), grid.y.len());
    let gx = (0..gnx * gny).map(|i| grid.x[i % gnx]).collect();
    let gy = (0..gnx * gny).map(|i| grid.y[i / gnx]).collect();
    let mut surface = crate::empty_workbook(&grid_name);
    surface.columns = xyz(gx, gy, grid.z, "Fit");
    surface.metadata = meta(Vec::new());
    let mut resid = crate::empty_workbook(&resid_name);
    resid.columns = xyz(d.x.clone(), d.y.clone(), r.residuals.clone(), "Residual");
    resid.metadata = meta(Vec::new());

    let message = format!(
        "Fitted {} to {nz}: {}; R² = {}, reduced χ² = {}. Report in {report_name}.",
        f.id,
        parameters
            .iter()
            .map(|p| format!("{} = {} ± {}", p.name, fmt(p.value), fmt(p.std_error)))
            .collect::<Vec<_>>()
            .join(", "),
        fmt(r.r_squared),
        fmt(r.reduced_chi2),
    );

    Ok(SurfaceTrial {
        function: f,
        parameters,
        result: r,
        rmse,
        output: crate::operations::Output {
            sheets: vec![report, surface, resid],
            message,
            ..Default::default()
        },
    })
}

/// Draw the grid and residuals. The enclosing fit transaction owns their undo step.
pub(crate) fn surface_contours(s: &mut Session, grid: usize, residual: usize) -> OpResult<()> {
    let sheet = &s.project.workbooks[residual];
    let scattered_x = sheet.columns[0].to_f64_vec();
    let scattered_y = sheet.columns[1].to_f64_vec();
    // One undo step with the enclosing fit (nested changes are published by the outer group).
    s.group("Surface fit", |s| {
        for sheet in [grid, residual] {
            // Residuals at scattered data points are no grid: interpolate them onto
            // one first (linear, empty outside the data), so the contour can be drawn.
            if sheet == residual && crate::gridding_ops::is_scattered(&scattered_x, &scattered_y) {
                let spec = crate::gridding_ops::GridXyzSpec {
                    method: crate::gridding_ops::GridMethod::Linear,
                    mask_outside_hull: true,
                    plot: Some(PlotKind::Contour),
                    ..crate::gridding_ops::GridXyzSpec::new(sheet, 0, 1, 2)
                };
                s.grid_xyz(&spec)?;
                continue;
            }
            let sel = PlotSelection {
                sheet,
                ys: vec![1],
                x: XAssign::Designated,
            };
            s.plot_selection(
                &[sel],
                &PlotRequest::new(PlotKind::Contour, PlotTarget::NewGraph),
            )?;
        }
        Ok(())
    })
}
