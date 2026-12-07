//! Nonlinear curve fitting of a plot (FIT-08) with a fit report (REP-01).
//!
//! [`Session::fit_plot`] fits a library function ([`novaplot_analysis::library`]) to the data
//! of a plot and, as one undo step, adds to the plot's workbook
//!
//! - a report sheet `FitNL1` (`FitNL2`, …): one row per parameter with Value, Standard Error,
//!   t-Value, Prob>|t| and the 95 % confidence limits, and a Statistic/Value block with N,
//!   DOF, reduced χ², RSS, R², adjusted R², RMSE, AIC, BIC, iterations and status;
//! - a curve sheet `FitNLCurve1`: the fitted curve on a fine grid (X, Fit) and the residuals
//!   on the data's X (X, Residual);
//! - a line plot of the fitted curve in the plot's layer.
//!
//! Masked and missing points are skipped. Errors leave the project unchanged.
//!
//! A user-defined function of the project ([`crate::user_functions`]) is fitted the same way
//! when the request names it as `user:<id>`; its report states the formula.
//!
//! Both sheets refer to the fitted graph by id ([`GRAPH_ID_KEY`]) and show its name
//! ([`GRAPH_KEY`] and the `source` text), and
//! follow when the graph is renamed or deleted; older files that stored the graph's index are
//! upgraded on load.

use std::borrow::Cow;
use std::sync::Arc;

use novaplot_analysis::fit::nonparametric::{self, NonparametricFit, NonparametricKind};
use novaplot_analysis::fit::{
    FitOptions, FitResult, ParamSpec, RobustMode, UserFunction, UserModel, Weights,
    fit_with_progress, student_t_quantile,
};
use novaplot_analysis::library::{LibraryModel, ParamInfo, by_id};
use novaplot_core::DocId;
use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot, PlotKind};

use crate::project::{Project, Workbook, sheet_address};
use crate::user_functions::{USER_PREFIX, user_function_id};
use crate::{OpResult, Session};

/// Number of points of the fitted curve.
pub const CURVE_POINTS: usize = 500;

/// Weighting of a fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum FitWeighting {
    /// All points have the same weight.
    #[default]
    None,
    /// Instrumental weighting (1/σ²) with σ from the named column of the plot's worksheet.
    Instrumental(String),
}

/// Interval drawn around the fitted curve.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitBand {
    /// Draw the fitted curve without a band.
    #[default]
    None,
    /// Uncertainty of the estimated curve.
    Confidence,
    /// Uncertainty for a new observation.
    Prediction,
}

novaplot_core::choice_enum!(FitBand {
    None => ("none", "None"),
    Confidence => ("confidence", "Confidence"),
    Prediction => ("prediction", "Prediction"),
});

/// Stopping criteria for the least-squares solver in a single-curve fit.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FitControls {
    /// Maximum number of solver iterations per weighted fit.
    pub max_iterations: i64,
    /// Relative change of the weighted sum of squares.
    pub ftol: f64,
    /// Relative change of the scaled parameters.
    pub xtol: f64,
    /// Orthogonality of the Jacobian to the residuals.
    pub gtol: f64,
}

impl Default for FitControls {
    fn default() -> Self {
        let opts = FitOptions::default();
        Self {
            max_iterations: opts.max_iterations as i64,
            ftol: opts.ftol,
            xtol: opts.xtol,
            gtol: opts.gtol,
        }
    }
}

novaplot_core::inspectable!(FitControls, "Solver", "Stopping criteria for a single-curve fit.", {
    essentials ["max_iterations", "ftol", "xtol", "gtol"]
    props {
        max_iterations: "Maximum iterations", "Maximum solver iterations per weighted fit.", kind = novaplot_core::props::PropKind::Int { min: 1, max: i64::MAX }, section = Appearance;
        ftol: "Sum of squares tolerance", "Relative change of the weighted sum of squares.", section = Appearance;
        xtol: "Parameter tolerance", "Relative change of the scaled parameters.", section = Appearance;
        gtol: "Gradient tolerance", "Orthogonality of the Jacobian to the residuals.", section = Appearance;
    }
    children {}
    lists {}
});

impl FitControls {
    /// Checks the limits and tolerances before starting a fit.
    pub fn validate(self) -> OpResult<()> {
        if usize::try_from(self.max_iterations)
            .ok()
            .filter(|n| *n > 0)
            .is_none()
        {
            return Err("Maximum fit iterations must be a positive integer.".into());
        }
        if [self.ftol, self.xtol, self.gtol]
            .iter()
            .any(|t| !(0.0..1.0).contains(t))
        {
            return Err("Fit tolerances must be finite numbers from 0 to less than 1.".into());
        }
        Ok(())
    }
}

/// What to fit (see [`Session::fit_plot`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FitRequest {
    /// Model id, e.g. `"Gauss"` or `"SmoothingSpline"` (case-insensitive), or a user
    /// function of the project as `user:<id>`.
    pub function: String,
    /// Start values and constraints per parameter; `None` = automatic guesses with the
    /// function's default bounds.
    pub params: Option<Vec<ParamSpec>>,
    /// Weighting.
    pub weights: FitWeighting,
    /// Only fit points with x in this range (inclusive, either order).
    pub x_range: Option<(f64, f64)>,
    /// Smoothing spline parameter. None uses the mean spacing of the data.
    pub smoothing: Option<f64>,
    /// Fit polynomial coefficients in z = (x − mean)/std.
    pub center_scale: bool,
    /// Solver stopping criteria.
    pub solver: FitControls,
    /// Residual reweighting.
    pub robust: RobustMode,
    /// Interval shown and kept with the fitted curve.
    pub band: FitBand,
    /// Coverage probability strictly between 0 and 1.
    pub band_level: f64,
    /// Use simultaneous coverage instead of pointwise coverage.
    pub band_simultaneous: bool,
    /// Source point indices to omit before fitting.
    pub excluded: Vec<usize>,
    /// Name, rules and validation settings of this fit.
    pub comparison: crate::fit_compare::FitComparison,
}

impl Default for FitRequest {
    fn default() -> Self {
        Self {
            function: String::new(),
            params: None,
            weights: FitWeighting::None,
            x_range: None,
            smoothing: None,
            center_scale: false,
            solver: FitControls::default(),
            robust: RobustMode::Off,
            band: FitBand::None,
            band_level: 0.95,
            band_simultaneous: false,
            excluded: Vec::new(),
            comparison: Default::default(),
        }
    }
}

/// Coordinates used to condition a polynomial fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct XScale {
    pub mean: f64,
    pub std: f64,
}

impl XScale {
    pub fn at(self, x: f64) -> f64 {
        (x - self.mean) / self.std
    }

    fn equation(self) -> String {
        format!("z = (x − {}) / {}", self.mean, self.std)
    }
}

impl FitRequest {
    /// Selects a model and clears the previous model's options when they no longer apply.
    pub fn select_model(&mut self, function: String) {
        if !function.eq_ignore_ascii_case(&self.function) {
            self.params = None;
            self.comparison.name.clear();
            self.smoothing = None;
            self.center_scale &= crate::fit_workbench::polynomial_degree(&function).is_some();
        }
        self.function = function;
        if NonparametricKind::from_id(&self.function).is_some() {
            self.robust = RobustMode::Off;
        }
    }

    pub(crate) fn validate_model_options(&self) -> OpResult<()> {
        let kind = NonparametricKind::from_id(&self.function);
        self.validate_band()?;
        self.solver.validate()?;
        self.comparison.validate()?;
        if kind.is_some() && self.robust != RobustMode::Off {
            return Err("Robust fitting requires a parametric model.".into());
        }
        if self.smoothing.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
            return Err("Smoothing p must be between 0 and 1.".into());
        }
        if self.smoothing.is_some() && kind != Some(NonparametricKind::SmoothingSpline) {
            return Err("Smoothing p is only available for the smoothing spline.".into());
        }
        if kind.is_some() && self.params.as_ref().is_some_and(|p| !p.is_empty()) {
            return Err("Nonparametric models have no coefficients.".into());
        }
        if self.center_scale && crate::fit_workbench::polynomial_degree(&self.function).is_none() {
            return Err("Center and scale is only available for polynomials.".into());
        }
        Ok(())
    }

    pub(crate) fn validate_band(&self) -> OpResult<()> {
        if self.band_level > 0.0 && self.band_level < 1.0 {
            Ok(())
        } else {
            Err("Band level must be between 0 and 100 percent.".into())
        }
    }

    pub(crate) fn x_scale(&self, x: &[f64]) -> OpResult<Option<XScale>> {
        if !self.center_scale {
            return Ok(None);
        }
        let n = x.len() as f64;
        let origin = x.first().copied().unwrap_or(0.0);
        let mean = origin + x.iter().map(|x| (x - origin) / n).sum::<f64>();
        let spread = x.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max);
        let std = spread
            * x.iter()
                .map(|x| ((x - mean) / spread).powi(2) / n)
                .sum::<f64>()
                .sqrt();
        if !(std > 0.0 && std.is_finite()) {
            return Err("Center and scale needs distinct X values with finite spread.".into());
        }
        Ok(Some(XScale { mean, std }))
    }

    /// Coordinates for evaluating a library model or guessing its initial parameters.
    pub fn model_x<'a>(&self, x: &'a [f64]) -> OpResult<Cow<'a, [f64]>> {
        Ok(scale_x(x, self.x_scale(x)?))
    }
}

pub(crate) fn scale_x(x: &[f64], scale: Option<XScale>) -> Cow<'_, [f64]> {
    scale.map_or(Cow::Borrowed(x), |s| {
        Cow::Owned(x.iter().map(|&x| s.at(x)).collect())
    })
}

/// One fitted parameter of a [`FitOutcome`].
#[derive(Debug, Clone, PartialEq)]
pub struct FitParameter {
    /// Name, e.g. `xc`.
    pub name: String,
    /// Fitted value.
    pub value: f64,
    /// Standard error (0 for fixed parameters).
    pub std_error: f64,
    /// Value / standard error (NaN for fixed parameters).
    pub t_value: f64,
    /// Two-sided probability of |t| under the null hypothesis value = 0.
    pub prob: f64,
    /// Lower 95 % confidence limit.
    pub lcl: f64,
    /// Upper 95 % confidence limit.
    pub ucl: f64,
    /// Held at its start value.
    pub fixed: bool,
}

/// Result of [`Session::fit_plot`].
#[derive(Debug, Clone, PartialEq)]
pub struct FitOutcome {
    /// Library id of the function.
    pub function: String,
    /// The function's formula.
    pub formula: String,
    /// Parameters with errors and confidence limits.
    pub parameters: Vec<FitParameter>,
    /// The full engine result (covariance, residuals, statistics, …).
    pub result: FitResult,
    /// Trace of the smoother matrix for a smoothing spline.
    pub effective_dof: Option<f64>,
    /// Actual smoothing parameter, including a data-selected value.
    pub smoothing: Option<f64>,
    /// Parametric Root-MSE (SD), √(reduced χ²), or √(RSS/n) for a nonparametric fit.
    /// For a parametric fit this is the residual SD in Y units for an unweighted
    /// fit, a unitless ratio for a weighted one.
    pub rmse: f64,
    /// Index of the report sheet in [`Project::workbooks`](crate::Project::workbooks).
    pub report_sheet: usize,
    /// Index of the curve sheet.
    pub curve_sheet: usize,
    /// Path of the fitted-curve plot in the graph.
    pub curve_plot: ObjectPath,
    /// Summary for the user.
    pub message: String,
    /// Index of the fit's record in [`Project::operations`](crate::Project::operations), so it
    /// can be re-run ([`Session::rerun`]); `None` for fits that are not recorded (ODR).
    pub record: Option<usize>,
}

/// A fit computed but not kept ([`Session::fit_try`]): what [`Session::fit_keep`] writes.
#[derive(Debug, Clone, PartialEq)]
pub struct FitTrial {
    /// What was fitted.
    pub request: FitRequest,
    /// Function id (`Gauss`, `user:<id>`).
    pub function: String,
    /// Its formula.
    pub formula: String,
    /// Parameters with errors and confidence limits.
    pub parameters: Vec<FitParameter>,
    /// The engine result (statistics, AIC, BIC, residuals, …).
    pub result: FitResult,
    /// Source point indices corresponding to residuals and robust weights.
    pub point_indices: Vec<usize>,
    /// Finite source points excluded by clicks or by rules.
    pub excluded_points: Vec<usize>,
    /// Validation error, if validation data were selected and could be evaluated.
    pub validation: Option<crate::fit_compare::ValidationScore>,
    /// Residual tests on the training points, in source order.
    pub diagnostics: novaplot_analysis::fit::diagnostics::ResidualDiagnostics,
    /// Parametric or nonparametric RMSE, as in [`FitOutcome::rmse`].
    pub rmse: f64,
    /// Number of points fitted.
    pub points: usize,
    /// Fitted nonparametric curve and effective degrees of freedom, where applicable.
    pub nonparametric: Option<Arc<NonparametricFit>>,
    pub(crate) x_scale: Option<XScale>,
    pub(crate) data: Arc<FitData>,
    pub(crate) domain: [f64; 2],
}

/// The points of a plot that take part in a fit: finite x and y, x in the range.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FitData {
    /// X values.
    pub x: Vec<f64>,
    /// Y values.
    pub y: Vec<f64>,
    /// σ per point for instrumental weighting.
    pub sigma: Option<Vec<f64>>,
    /// Source point indices of the returned values.
    pub indices: Vec<usize>,
}

impl Session {
    /// The data of plot `plot` in layer `layer` of graph `graph` that a fit with `request`
    /// would use (masked and missing points skipped).
    pub fn fit_data(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
    ) -> OpResult<FitData> {
        fit_data_of(&self.project, graph, layer, plot, request)
    }
}

/// [`Session::fit_data`] of `project` (it reads nothing else of the session).
pub(crate) fn fit_data_of(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    request: &FitRequest,
) -> OpResult<FitData> {
    let p = project
        .graphs
        .get(graph)
        .ok_or_else(|| {
            format!(
                "There is no graph {graph} (the project has {}).",
                project.graphs.len()
            )
        })?
        .layers
        .get(layer)
        .and_then(|l| l.plots.get(plot))
        .ok_or_else(|| format!("Graph {graph} has no plot layer:{layer}/plot:{plot}."))?;
    if project.source_sheet(&p.source).is_none() {
        return Err(format!(
            "The worksheet {} of the plot is missing.",
            p.source
        ));
    }
    // Grouped plots read only the rows of their group.
    let values = |sheet: &str, c: &str| {
        project
            .source_values(sheet, c)
            .ok_or_else(|| format!("Worksheet {sheet} has no column '{c}'."))
    };
    let col = |c: &str| values(&p.source, c);
    // X may come from another sheet; rows are paired by index.
    let xs = values(p.x_sheet(), &p.x_column)?;
    let ys = col(&p.y_column)?;
    let sig = match &request.weights {
        FitWeighting::None => None,
        FitWeighting::Instrumental(c) => Some(col(c)?),
    };
    let (lo, hi) = match request.x_range {
        Some((a, b)) => (a.min(b), a.max(b)),
        None => (f64::NEG_INFINITY, f64::INFINITY),
    };
    let mut d = FitData {
        sigma: sig.as_ref().map(|_| Vec::new()),
        ..FitData::default()
    };
    let excluded: std::collections::HashSet<_> = request.excluded.iter().copied().collect();
    for (i, (&x, &y)) in xs.iter().zip(&ys).enumerate() {
        let s = sig.as_ref().map(|s| s.get(i).copied().unwrap_or(f64::NAN));
        if x.is_finite()
            && y.is_finite()
            && x >= lo
            && x <= hi
            && s.is_none_or(f64::is_finite)
            && !excluded.contains(&i)
            && !request.comparison.rules.iter().any(|r| r.excludes_xy(x, y))
        {
            if let (Some(s), FitWeighting::Instrumental(c)) = (s, &request.weights)
                && s <= 0.0
            {
                return Err(format!(
                    "Row {} of the error column '{c}' is {s}; instrumental weighting needs σ > 0 (mask the row to skip it).",
                    i + 1
                ));
            }
            d.x.push(x);
            d.y.push(y);
            d.indices.push(i);
            if let (Some(v), Some(s)) = (&mut d.sigma, s) {
                v.push(s);
            }
        }
    }
    Ok(d)
}

impl Session {
    /// Fits a library function to plot `plot` in layer `layer` of graph `graph` and adds the
    /// report sheet, the curve sheet and the fitted-curve plot as one undo step (see the
    /// module documentation), with a record of the fit (operation `fit`), so it can be
    /// re-run. Fails without changing anything if the function is unknown, there are too few
    /// points or the fit does not converge. The same as [`fit_compute`](Self::fit_compute)
    /// followed by [`fit_commit`](Self::fit_commit).
    pub fn fit_plot(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
    ) -> OpResult<FitOutcome> {
        let trial = self.fit_compute(graph, layer, plot, request)?;
        self.fit_commit(graph, layer, plot, &trial)
    }

    /// Fits `request` to plot `plot` in layer `layer` of graph `graph` without changing
    /// anything: parameters with errors, goodness of fit (R², χ², AIC, BIC) and residuals,
    /// to compare models before one is kept ([`fit_keep`](Self::fit_keep)). The same as
    /// [`fit_compute`](Self::fit_compute).
    pub fn fit_try(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
    ) -> OpResult<FitTrial> {
        self.fit_compute(graph, layer, plot, request)
    }

    /// The fit of `request` to plot `plot` in layer `layer` of graph `graph`, without changing
    /// anything (pure; for previews and the fit workbench). Keep it with
    /// [`fit_commit`](Self::fit_commit).
    pub fn fit_compute(
        &self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: &FitRequest,
    ) -> OpResult<FitTrial> {
        fit_trial(&self.project, graph, layer, plot, request, &[], None)
    }

    /// Keeps `trial` (from [`fit_try`](Self::fit_try) on the same plot): adds its report
    /// sheet, curve sheet and fitted-curve plot as one undo step, without fitting again. The
    /// same as [`fit_commit`](Self::fit_commit).
    pub fn fit_keep(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        trial: &FitTrial,
    ) -> OpResult<FitOutcome> {
        self.fit_commit(graph, layer, plot, trial)
    }

    /// Applies `trial` (from [`fit_compute`](Self::fit_compute) on the same plot) as the
    /// operation `fit` ([`crate::operations::FitOp`]): its report sheet, curve sheet and
    /// fitted-curve plot are added as one undo step, without fitting again, with a record that
    /// re-runs the fit from its fitted values (in mode auto when the data change).
    pub fn fit_commit(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        trial: &FitTrial,
    ) -> OpResult<FitOutcome> {
        self.fit_commit_to(graph, layer, plot, trial, Default::default())
    }

    /// [`fit_commit`](Self::fit_commit) with the results going to `destination` (the
    /// data's book, a new book, or also columns of the data sheet).
    pub fn fit_commit_to(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        trial: &FitTrial,
        destination: crate::operations::FitDestination,
    ) -> OpResult<FitOutcome> {
        self.project.assign_ids();
        let sheets = single_fit_sheets(&self.project, graph, layer, plot, trial)?;
        let columns = if destination == crate::operations::FitDestination::DataSheet {
            fit_value_columns(&self.project, graph, layer, plot, trial)?
        } else {
            Vec::new()
        };
        let g = self.graph(graph)?;
        let mut options =
            crate::operations::FitOptions::single(g.doc.id, layer, plot, &trial.request);
        options.destination = destination;
        let inputs = fit_inputs(
            &self.project,
            graph,
            &[(layer, plot)],
            &trial.request.weights,
        )?;
        let index = g.layers[layer].plots.len();
        let FitSheets {
            report,
            curve,
            parameters,
            rmse,
            message,
        } = sheets;
        let output = crate::operations::Output {
            columns,
            sheets: vec![report, curve],
            message: message.clone(),
            warnings: Vec::new(),
        };
        let json = serde_json::to_value(&options).map_err(|e| e.to_string())?;
        let out = self.apply_output("fit", inputs, json, output)?;
        Ok(FitOutcome {
            function: trial.function.clone(),
            formula: trial.formula.clone(),
            parameters,
            result: trial.result.clone(),
            effective_dof: trial.nonparametric.as_ref().and_then(|f| f.effective_dof),
            smoothing: trial.nonparametric.as_ref().and_then(|f| f.smoothing),
            rmse,
            report_sheet: out.sheets[0],
            curve_sheet: out.sheets[1],
            curve_plot: ObjectPath::parse(&format!("layer:{layer}/plot:{index}")),
            message,
            record: Some(out.record),
        })
    }
}

/// The user function `id` (without `user:`) of `project`, if any.
fn user_function_in<'p>(project: &'p Project, id: &str) -> Option<&'p UserFunction> {
    project
        .user_functions
        .iter()
        .find(|f| f.id.eq_ignore_ascii_case(id))
}

/// Starts the free parameters of `specs` at `starts` (the fitted values of an earlier run,
/// kept within the bounds) when there is one value per parameter; else `specs` unchanged.
pub(crate) fn with_starts(mut specs: Vec<ParamSpec>, starts: &[f64]) -> Vec<ParamSpec> {
    if starts.len() != specs.len() {
        return specs;
    }
    for (s, &v) in specs.iter_mut().zip(starts) {
        if s.fixed || !v.is_finite() {
            continue;
        }
        let v = s.lower.map_or(v, |l| v.max(l));
        s.initial = s.upper.map_or(v, |u| v.min(u));
    }
    specs
}

/// The fit of `request` to plot `plot` of layer `layer` of graph `graph` of `project`
/// ([`Session::fit_compute`]); the free parameters start at `starts` if it has one value per
/// parameter (a re-run of a recorded fit), else at the given or guessed start values.
pub(crate) fn fit_trial(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    request: &FitRequest,
    starts: &[f64],
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<FitTrial> {
    request.validate_model_options()?;
    let data = fit_data_of(project, graph, layer, plot, request)?;
    let residual_limit = request
        .comparison
        .rules
        .iter()
        .copied()
        .filter(|r| r.uses_residuals())
        .map(|r| r.threshold)
        .reduce(f64::min);
    let mut trial = if let Some(k) = residual_limit {
        let stage = |lo: f64, hi: f64| {
            move |p: f64| {
                if let Some(handle) = progress {
                    (handle.report)(lo + (hi - lo) * p);
                }
            }
        };
        let first = stage(0.0, 0.5);
        let second = stage(0.5, 1.0);
        let first = progress.map(|p| novaplot_analysis::Progress {
            report: &first,
            cancelled: p.cancelled,
        });
        let second = progress.map(|p| novaplot_analysis::Progress {
            report: &second,
            cancelled: p.cancelled,
        });
        let mut initial = fit_trial_on(project, request, starts, first.as_ref(), data)?;
        let dof = if initial.nonparametric.is_some() {
            initial.points
        } else {
            initial.result.dof
        };
        let sigma =
            (initial.result.residuals.iter().map(|r| r * r).sum::<f64>() / dof as f64).sqrt();
        let mut filtered = FitData {
            sigma: initial.data.sigma.as_ref().map(|_| Vec::new()),
            ..FitData::default()
        };
        let mut excluded = Vec::new();
        for (i, &point) in initial.data.indices.iter().enumerate() {
            if initial.result.residuals[i].abs() > k * sigma {
                excluded.push(point);
            } else {
                filtered.indices.push(point);
                filtered.x.push(initial.data.x[i]);
                filtered.y.push(initial.data.y[i]);
                if let Some((new, old)) = filtered.sigma.as_mut().zip(initial.data.sigma.as_ref()) {
                    new.push(old[i]);
                }
            }
        }
        if !excluded.is_empty() {
            initial = fit_trial_on(
                project,
                request,
                &initial.result.params,
                second.as_ref(),
                filtered,
            )?;
            initial.excluded_points = excluded;
        } else if let Some(p) = progress {
            (p.report)(1.0);
        }
        initial
    } else {
        fit_trial_on(project, request, starts, progress, data)?
    };
    if !request.excluded.is_empty() || !request.comparison.rules.is_empty() {
        let all = fit_data_of(project, graph, layer, plot, &FitRequest::default())?;
        let clicked: std::collections::HashSet<_> = request.excluded.iter().copied().collect();
        for ((i, x), y) in all.indices.into_iter().zip(all.x).zip(all.y) {
            if clicked.contains(&i) || request.comparison.rules.iter().any(|r| r.excludes_xy(x, y))
            {
                trial.excluded_points.push(i);
            }
        }
        trial.excluded_points.sort_unstable();
        trial.excluded_points.dedup();
    }
    trial.validation = crate::fit_compare::validation_score(project, graph, layer, plot, &trial)?;
    trial.diagnostics = crate::fit_compare::diagnostics(&trial);
    Ok(trial)
}

fn fit_trial_on(
    project: &Project,
    request: &FitRequest,
    starts: &[f64],
    progress: Option<&novaplot_analysis::Progress<'_>>,
    data: FitData,
) -> OpResult<FitTrial> {
    let domain = crate::operations::fit_evaluate::fit_domain(&data.x);
    let weights = data.sigma.clone().map_or(Weights::None, Weights::Sigma);
    if let Some(kind) = NonparametricKind::from_id(&request.function) {
        if progress.is_some_and(|p| (p.cancelled)()) {
            return Err("Cancelled.".into());
        }
        let (curve, result) =
            nonparametric::fit(kind, &data.x, &data.y, &weights, request.smoothing)
                .map_err(|e| format!("The fit failed: {e}."))?;
        if let Some(p) = progress {
            if (p.cancelled)() {
                return Err("Cancelled.".into());
            }
            (p.report)(1.0);
        }
        return Ok(FitTrial {
            request: request.clone(),
            function: kind.id().into(),
            formula: kind.name().into(),
            parameters: Vec::new(),
            rmse: (result.rss / result.n_used as f64).sqrt(),
            points: result.n_used,
            result,
            point_indices: data.indices.clone(),
            excluded_points: Vec::new(),
            validation: None,
            diagnostics: Default::default(),
            nonparametric: Some(Arc::new(curve)),
            x_scale: None,
            data: Arc::new(data),
            domain,
        });
    }
    let x_scale = request.x_scale(&data.x)?;
    let options = FitOptions {
        robust: request.robust,
        max_iterations: request.solver.max_iterations as usize,
        ftol: request.solver.ftol,
        xtol: request.solver.xtol,
        gtol: request.solver.gtol,
        ..Default::default()
    };
    let x = scale_x(&data.x, x_scale);
    let (function, formula, names, r) = if let Some(id) = user_function_id(&request.function) {
        let f = user_function_in(project, id)
            .ok_or_else(|| format!("There is no user fit function '{id}'. Define it first."))?;
        let compiled = f
            .compile()
            .map_err(|e| format!("The fit function {} is not valid: {e}", f.name))?;
        let full_id = format!("{USER_PREFIX}{}", f.id);
        let names = f.param_names();
        let specs = checked_specs_named(&full_id, &names, request.params.as_deref(), || f.specs())?;
        let specs = with_starts(specs, starts);
        check_points(&full_id, &data.x, &specs)?;
        let r = fit_with_progress(
            &UserModel::new(&compiled, &data.x),
            &data.y,
            &weights,
            &specs,
            &options,
            progress,
        )
        .map_err(|e| format!("The fit failed: {e}."))?;
        let names: Vec<String> = names.iter().map(|&n| n.to_owned()).collect();
        (full_id, f.expression().0.to_owned(), names, r)
    } else {
        let f = by_id(&request.function)
            .ok_or_else(|| format!("There is no fit function '{}'.", request.function))?;
        let specs = checked_specs(f.id, f.params, request.params.as_deref(), || {
            f.default_specs(&x, &data.y)
        })?;
        let specs = with_starts(specs, if x_scale.is_some() { &[] } else { starts });
        check_points(f.id, &data.x, &specs)?;
        let r = fit_with_progress(
            &LibraryModel::new(f, &x),
            &data.y,
            &weights,
            &specs,
            &options,
            progress,
        )
        .map_err(|e| format!("The fit failed: {e}."))?;
        let names = f.params.iter().map(|p| p.name.to_owned()).collect();
        let formula = x_scale.map_or_else(
            || f.formula.to_owned(),
            |s| format!("{} where {}", f.formula.replace('x', "z"), s.equation()),
        );
        (f.id.to_owned(), formula, names, r)
    };
    check_converged(&r)?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    Ok(FitTrial {
        request: request.clone(),
        function,
        formula,
        parameters: parameters_named(&refs, &r),
        rmse: r.reduced_chi2.sqrt(),
        points: data.x.len(),
        result: r,
        point_indices: data.indices.clone(),
        excluded_points: Vec::new(),
        validation: None,
        diagnostics: Default::default(),
        nonparametric: None,
        x_scale,
        data: Arc::new(data),
        domain,
    })
}

/// The report and curve sheets of `trial` (fitted to plot `plot` of layer `layer` of graph
/// `graph` of `project`), as [`Session::fit_commit`] adds them.
pub(crate) fn single_fit_sheets(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    trial: &FitTrial,
) -> OpResult<FitSheets> {
    let request = &trial.request;
    let data = &trial.data;
    let f;
    let (desc, metadata) = if let Some(curve) = &trial.nonparametric {
        (
            FnDesc {
                id: trial.function.clone(),
                formula: trial.formula.clone(),
                names: Vec::new(),
                curve: Box::new(|x, _| curve.eval(x)),
            },
            Vec::new(),
        )
    } else {
        f = crate::fit_modes::mode_function(project, &request.function)?;
        let metadata = f.metadata();
        let mut desc = f.desc();
        if let Some(scale) = trial.x_scale {
            let curve = desc.curve;
            desc.curve = Box::new(move |x, p| curve(&scale_x(x, Some(scale)), p));
            desc.formula.clone_from(&trial.formula);
        }
        (desc, metadata)
    };
    let extras = FitExtras {
        metadata,
        nonparametric: trial.nonparametric.clone(),
        ..Default::default()
    };
    let mut sheets = fit_sheets(
        project,
        graph,
        layer,
        plot,
        &desc,
        data,
        &trial.result,
        request,
        &extras,
    );
    if !request.comparison.name.is_empty() {
        sheets
            .report
            .metadata
            .push(("fit name".into(), request.comparison.name.clone()));
    }
    if let Some(score) = trial.validation {
        sheets.report.metadata.extend([
            ("validation points".into(), score.points.to_string()),
            ("validation SSE".into(), fmt(score.sse)),
            ("validation RMSE".into(), fmt(score.rmse)),
        ]);
    }
    crate::operations::fit_evaluate::save_model(&mut sheets.curve, trial);
    if request.band != FitBand::None {
        let grid = fit_grid(&data.x, CURVE_POINTS);
        let widths = fit_band_widths(project, trial, &grid)?;
        if !widths.is_empty() {
            let n = sheets.curve.columns[0].len();
            let unit = sheets.curve.columns[1].meta.units.clone();
            for name in BAND_COLUMNS {
                let mut c = column(
                    sheets.curve.columns.len(),
                    name,
                    ColumnRole::YErr,
                    Column::from_f64(padded(widths.clone(), n)),
                );
                c.meta.units.clone_from(&unit);
                c.meta.comments = format!(
                    "{} % {} band offset from the fit.",
                    fmt(100.0 * request.band_level),
                    request.band.label().to_lowercase()
                );
                sheets.curve.columns.push(c);
            }
        }
    }
    Ok(sheets)
}

/// The fitted value and the residual (data − fit) of each row of the data sheet of plot
/// `plot` (layer `layer`, graph `graph`) for `trial`, as two columns for the end of that
/// sheet: the model is evaluated at every row's X, also of rows left out of the fit.
pub(crate) fn fit_value_columns(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    trial: &FitTrial,
) -> OpResult<Vec<Column>> {
    let p = project
        .graphs
        .get(graph)
        .and_then(|g| g.layers.get(layer))
        .and_then(|l| l.plots.get(plot))
        .ok_or_else(|| format!("Graph {graph} has no plot layer:{layer}/plot:{plot}."))?;
    let sheet = project
        .source_sheet(&p.source)
        .ok_or_else(|| format!("The worksheet {} of the plot is missing.", p.source))?;
    let y_col = sheet
        .column(&p.y_column)
        .ok_or_else(|| format!("Worksheet {} has no column '{}'.", p.source, p.y_column))?;
    let ys = y_col.to_f64_vec();
    if project
        .source_values(&p.source, &p.y_column)
        .is_some_and(|v| v.len() != ys.len())
    {
        return Err(
            "This plot draws only some rows of its sheet (a group), so its fit cannot be added \
             as columns of the sheet. Keep it to sheets in the data's book or a new book."
                .into(),
        );
    }
    let xs = project
        .source_sheet(p.x_sheet())
        .and_then(|wb| wb.column(&p.x_column))
        .map(|c| padded(c.to_f64_vec(), ys.len()))
        .ok_or_else(|| format!("Worksheet {} has no column '{}'.", p.x_sheet(), p.x_column))?;
    let xs = &xs[..ys.len()];
    let fit: Vec<f64> = if let Some(curve) = &trial.nonparametric {
        curve.eval(xs)
    } else {
        let f = crate::fit_modes::mode_function(project, &trial.request.function)?;
        let desc = f.desc();
        (desc.curve)(&scale_x(xs, trial.x_scale), &trial.result.params)
    };
    let residual: Vec<f64> = ys.iter().zip(&fit).map(|(y, f)| y - f).collect();
    let data = if y_col.meta.long_name.is_empty() {
        p.y_column.clone()
    } else {
        y_col.meta.long_name.clone()
    };
    let comment = format!(
        "{} fit of {data}, evaluated at the X of each row.",
        trial.function
    );
    let mut columns = vec![
        column(
            0,
            &format!("Fit of {data}"),
            ColumnRole::Y,
            Column::from_f64(fit),
        ),
        column(
            1,
            &format!("Residual of {data}"),
            ColumnRole::Y,
            Column::from_f64(residual),
        ),
    ];
    for c in &mut columns {
        c.meta.units.clone_from(&y_col.meta.units);
        c.meta.comments.clone_from(&comment);
    }
    Ok(columns)
}

/// The two offsets used by the fitted curve's shaded error band.
pub(crate) const BAND_COLUMNS: [&str; 2] = ["Band lower offset", "Band upper offset"];

/// Uniform X grid for both the workbench and the curve sheet.
pub(crate) fn fit_grid(x: &[f64], n: usize) -> Vec<f64> {
    let lo = x.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (0..n)
        .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
        .collect()
}

/// Half-widths of the request's selected interval evaluated on the supplied X grid.
pub(crate) fn fit_band_widths(
    project: &Project,
    trial: &FitTrial,
    grid: &[f64],
) -> OpResult<Vec<f64>> {
    let request = &trial.request;
    if request.band == FitBand::None {
        return Ok(Vec::new());
    }
    let r = &trial.result;
    if let Some(f) = &trial.nonparametric {
        let dof = r.n_used as f64 - f.effective_dof.unwrap_or(r.n_used as f64);
        return Ok(if dof > 0.0 {
            let z = student_t_quantile(0.5 + request.band_level / 2.0, f64::INFINITY);
            vec![z * (r.rss / dof).sqrt(); grid.len()]
        } else {
            Vec::new()
        });
    }
    let f = crate::fit_modes::mode_function(project, &trial.function)?;
    let x = scale_x(grid, trial.x_scale);
    let (confidence, prediction) = novaplot_analysis::fit::bands_with_coverage(
        &*f.model(&x),
        r,
        request.band_level,
        request.band_simultaneous,
    );
    Ok(if request.band == FitBand::Confidence {
        confidence
    } else {
        prediction
    })
}

/// The inputs of the record of a fit to `plots` (layer, plot) of graph `graph`: the Y columns
/// (and the σ column of `weights`) of the first plot's worksheet, and its X column if it is in
/// that worksheet, so the fit runs again when they change.
pub(crate) fn fit_inputs(
    project: &Project,
    graph: usize,
    plots: &[(usize, usize)],
    weights: &FitWeighting,
) -> OpResult<crate::operations::Inputs> {
    let g = project
        .graphs
        .get(graph)
        .ok_or_else(|| format!("There is no graph {graph}."))?;
    let plot = |(l, p): (usize, usize)| {
        g.layers
            .get(l)
            .and_then(|ly| ly.plots.get(p))
            .ok_or_else(|| format!("Graph {} has no plot layer:{l}/plot:{p}.", g.name))
    };
    let first = plot(*plots.first().ok_or("A fit needs a plot.")?)?;
    let book = project
        .source_index(&first.source)
        .ok_or_else(|| format!("The worksheet {} of the plot is missing.", first.source))?;
    let wb = &project.workbooks[book];
    let mut columns: Vec<String> = Vec::new();
    for &lp in plots {
        let p = plot(lp)?;
        if project.source_index(&p.source) == Some(book)
            && wb.column(&p.y_column).is_some()
            && !columns.contains(&p.y_column)
        {
            columns.push(p.y_column.clone());
        }
    }
    if let FitWeighting::Instrumental(c) = weights
        && wb.column(c).is_some()
        && !columns.contains(c)
    {
        columns.push(c.clone());
    }
    if columns.is_empty() {
        return Err(format!(
            "The Y column {} of the plot is not a column of {}.",
            first.y_column, wb.name
        ));
    }
    let x = (project.source_index(first.x_sheet()) == Some(book)
        && wb.column(&first.x_column).is_some())
    .then(|| first.x_column.clone());
    Ok(crate::operations::Inputs {
        sheet: wb.doc.id,
        columns,
        x,
        range: None,
    })
}

/// The fitted-curve plot of a fit of `function` to plot `plot` of layer `layer` of graph
/// `graph`, drawing columns A and B of the curve sheet `curve_name`, to be added as the
/// layer's last plot.
pub(crate) fn fit_curve_plot(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    curve_name: &str,
    function: &str,
) -> Plot {
    let ly = &project.graphs[graph].layers[layer];
    let plot_name = ly.plots[plot].display_name(project);
    let index = ly.plots.len();
    let color = curve_palette_index(&ly.plots, plot, index);
    let mut fit_plot = Plot::new(curve_name, "A", "B", color).with_kind(PlotKind::Line);
    fit_plot.name = fit_title(function, &plot_name);
    fit_plot.line.width = 2.0;
    fit_plot
}

/// The report and curve sheets of a single-plot fit, before they are added to the project.
pub(crate) struct FitSheets {
    /// The report sheet `FitNL<k>`.
    pub report: Workbook,
    /// The curve sheet `FitNLCurve<k>`.
    pub curve: Workbook,
    /// Parameters with errors and confidence limits.
    pub parameters: Vec<FitParameter>,
    /// Root-MSE (SD).
    pub rmse: f64,
    /// Summary for the user.
    pub message: String,
}

impl Session {
    /// Adds the report sheet, the curve sheet and the fitted-curve plot of the fit `r` of
    /// `f` to plot `plot` (data `data`) as one undo step, without a record; `extras` marks
    /// other fit methods (ODR).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_fit_sheets_desc(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        f: &FnDesc<'_>,
        data: &FitData,
        r: FitResult,
        request: &FitRequest,
        extras: &FitExtras,
    ) -> OpResult<FitOutcome> {
        let sheets = fit_sheets(
            &self.project,
            graph,
            layer,
            plot,
            f,
            data,
            &r,
            request,
            extras,
        );
        let source = &self.project.graphs[graph].layers[layer].plots[plot].source;
        let book = self
            .project
            .workbooks
            .iter()
            .position(|w| &w.name == source)
            .expect("checked by fit_data");
        let at = self
            .project
            .sheets_of(book)
            .iter()
            .max()
            .map_or(0, |m| m + 1);
        let fit_plot = fit_curve_plot(&self.project, graph, layer, plot, &sheets.curve.name, &f.id);
        let index = self.project.graphs[graph].layers[layer].plots.len();
        let curve_plot = ObjectPath::parse(&format!("layer:{layer}/plot:{index}"));
        let FitSheets {
            report,
            curve,
            parameters,
            rmse,
            message,
        } = sheets;
        let label = extras.label.unwrap_or("Nonlinear fit");
        self.transact(label, None, |s| {
            s.project.workbooks.insert(at, report);
            s.project.workbooks.insert(at + 1, curve);
            s.project.graphs[graph].layers[layer].plots.push(fit_plot);
            Ok(())
        })?;
        if let Some(b) = self.active_book.filter(|&b| b >= at) {
            self.active_book = Some(b + 2);
        }
        Ok(FitOutcome {
            function: f.id.clone(),
            formula: f.formula.clone(),
            parameters,
            result: r,
            effective_dof: None,
            smoothing: None,
            rmse,
            report_sheet: at,
            curve_sheet: at + 1,
            curve_plot,
            message,
            record: None,
        })
    }
}

/// The report and curve sheets of the fit `r` of `f` to plot `plot` (data `data`) of layer
/// `layer` of graph `graph` of `project`, named `FitNL<k>` and `FitNLCurve<k>` with the
/// first free `k` of the plot's workbook; `extras` marks other fit methods.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fit_sheets(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    f: &FnDesc<'_>,
    data: &FitData,
    r: &FitResult,
    request: &FitRequest,
    extras: &FitExtras,
) -> FitSheets {
    let names: Vec<&str> = f.names.iter().map(String::as_str).collect();
    let parameters = parameters_named(&names, r);
    let rmse = if extras.nonparametric.is_some() {
        (r.rss / r.n_used as f64).sqrt()
    } else {
        r.reduced_chi2.sqrt()
    };

    let source_plot = &project.graphs[graph].layers[layer].plots[plot];
    let plot_name = source_plot.display_name(project);
    let source = source_plot.source.clone();
    let book = project
        .workbooks
        .iter()
        .position(|w| w.name == source)
        .expect("checked by fit_data");
    let book_name = project.workbooks[book].book_name().to_owned();
    let sheets = project.sheets_of(book);
    let taken: Vec<String> = sheets
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let k = (1..)
        .find(|k| {
            !taken.contains(&format!("FitNL{k}")) && !taken.contains(&format!("FitNLCurve{k}"))
        })
        .expect("a free number");
    let report_name = sheet_address(&book_name, &format!("FitNL{k}"));
    let curve_name = sheet_address(&book_name, &format!("FitNLCurve{k}"));
    let graph_name = project.graphs[graph].name.clone();
    let graph_id = project.graphs[graph].doc.id.to_string();
    let source_desc =
        format!("{source}: {plot_name} (graph {graph_name}, layer:{layer}/plot:{plot})");

    let mut report = crate::empty_workbook(&report_name);
    report.columns = if let Some(fit) = &extras.nonparametric {
        nonparametric_report(fit, r, rmse)
    } else {
        report_columns(&parameters, r, rmse)
    };
    report.metadata = vec![
        ("function".into(), f.id.clone()),
        (
            "formula".into(),
            if extras.nonparametric.is_some() {
                f.formula.clone()
            } else {
                format!("y = {}", f.formula)
            },
        ),
        ("source".into(), source_desc.clone()),
        (GRAPH_KEY.into(), graph_name.clone()),
        (GRAPH_ID_KEY.into(), graph_id.clone()),
        ("weighting".into(), weighting_label(&request.weights)),
        ("status".into(), r.status.to_string()),
    ];
    report.metadata.extend(extras.metadata.iter().cloned());
    if request.robust != RobustMode::Off {
        report.metadata.extend([
            ("robust fitting".into(), request.robust.label().into()),
            ("robust iterations".into(), r.robust_iterations.to_string()),
            ("robust converged".into(), r.robust_converged.to_string()),
            (
                "standard errors".into(),
                "Computed from the final weighted fit.".into(),
            ),
        ]);
        if let Some(column) = report.columns.get_mut(2) {
            column.meta.comments = "Standard errors from the final weighted fit.".into();
        }
    }
    let bounds: Vec<_> = names
        .iter()
        .zip(&r.at_bound)
        .filter_map(|(&name, &at_bound)| at_bound.then_some(name))
        .collect();
    if !bounds.is_empty() {
        report
            .metadata
            .push(("parameters at bounds".into(), bounds.join(", ")));
    }
    if request.center_scale {
        report
            .metadata
            .push(("center and scale".into(), "true".into()));
    }
    if let Some((a, b)) = request.x_range {
        report
            .metadata
            .push(("x range".into(), format!("{a} … {b}")));
    }
    let mut curve = crate::empty_workbook(&curve_name);
    let (x_unit, y_unit) = crate::fit_results::plot_units_of(project, graph, layer, plot);
    curve.columns = curve_columns(f, data, r);
    for (c, unit, comment) in [
        (0, &x_unit, String::new()),
        (1, &y_unit, fit_title(&f.id, &plot_name)),
        (2, &x_unit, String::new()),
        (3, &y_unit, format!("Residuals of {plot_name} (data − fit)")),
    ] {
        curve.columns[c].meta.units = unit.clone();
        curve.columns[c].meta.comments = comment;
    }
    if extras.nonparametric.is_none() {
        let x_unit = if request.center_scale { "" } else { &x_unit };
        let mut units: Vec<String> = parameters
            .iter()
            .map(|p| crate::fit_results::parameter_unit(&f.id, &p.name, x_unit, &y_unit))
            .collect();
        units.resize(report.columns[0].len(), String::new());
        report.columns.push(column(
            report.columns.len(),
            "Unit",
            ColumnRole::Label,
            Column::from_text(units),
        ));
    }
    curve.metadata = vec![
        ("function".into(), f.id.clone()),
        ("source".into(), source_desc),
        (GRAPH_KEY.into(), graph_name),
        (GRAPH_ID_KEY.into(), graph_id),
    ];

    let message = if extras.nonparametric.is_some() {
        format!(
            "Fitted {} to {plot_name}. R² = {}, RMSE = {}. Report in {report_name}.",
            f.formula,
            fmt(r.r_squared),
            fmt(rmse)
        )
    } else {
        format!(
            "{}Fitted {} to {plot_name}: {}; R² = {}, reduced χ² = {}. Report in {report_name}.",
            extras.prefix,
            f.id,
            parameters
                .iter()
                .map(|p| format!("{} = {} ± {}", p.name, fmt(p.value), fmt(p.std_error)))
                .collect::<Vec<_>>()
                .join(", "),
            fmt(r.r_squared),
            fmt(r.reduced_chi2),
        )
    };
    FitSheets {
        report,
        curve,
        parameters,
        rmse,
        message,
    }
}

impl Session {
    /// Index of the graph whose plot the fit report (or curve sheet) `sheet` describes:
    /// `None` if `sheet` is not a fit sheet or the graph was deleted. Follows renames and
    /// reordering of graphs.
    pub fn fit_report_graph(&self, sheet: usize) -> Option<usize> {
        let wb = self.project.workbooks.get(sheet)?;
        if !is_fit_sheet(wb) {
            return None;
        }
        self.project.graph_pos(graph_id(wb)?)
    }
}

/// Metadata key of fit reports and curve sheets: the id of the fitted graph
/// ([`novaplot_core::DocId`]). The link follows the graph through rename, reorder and undo.
pub const GRAPH_ID_KEY: &str = "graph id";

/// The graph id a fit sheet refers to.
fn graph_id(wb: &Workbook) -> Option<DocId> {
    meta(wb, GRAPH_ID_KEY)?.parse().ok().map(DocId)
}

/// Metadata key of fit reports and curve sheets: the name of the fitted graph as the user
/// reads it, kept up to date from [`GRAPH_ID_KEY`]; empty after the graph was deleted.
pub const GRAPH_KEY: &str = "graph";

fn meta<'a>(wb: &'a Workbook, key: &str) -> Option<&'a str> {
    wb.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// A report or curve sheet of [`Session::fit_plot`]: a `function` entry and a `source` of
/// the form `Sheet: plot (graph …, layer:…)`.
pub(crate) fn is_fit_sheet(wb: &Workbook) -> bool {
    meta(wb, "function").is_some()
        && meta(wb, "source").is_some_and(|s| s.contains(" (graph ") && s.contains(", layer:"))
}

/// Sets the readable graph reference of fit sheet `wb` (name and `source` text) from graph
/// `old` to `new`, or marks it as deleted (`None`).
fn retarget_fit_sheet(wb: &mut Workbook, old: &str, new: Option<&str>) {
    let needle = format!(" (graph {old}, layer:");
    let label = new.map_or_else(|| format!("{old} (deleted)"), str::to_owned);
    for (key, value) in &mut wb.metadata {
        if key == GRAPH_KEY {
            *value = new.unwrap_or_default().to_owned();
        } else if key == "source"
            && let Some(at) = value.rfind(&needle)
        {
            *value = format!(
                "{} (graph {label}, layer:{}",
                &value[..at],
                &value[at + needle.len()..]
            );
        }
    }
}

/// Keeps the readable graph references of fit reports up to date after an edit that
/// changed the graphs: each sheet finds its graph by id and takes its current name, or is
/// marked as deleted. Undo restores the sheets with the graphs, so the link comes back.
pub(crate) fn follow_graph_changes(before: &crate::Documents<Graph>, project: &mut Project) {
    if before.len() == project.graphs.len()
        && before
            .iter()
            .zip(&project.graphs)
            .all(|(a, b)| a.name == b.name)
    {
        return;
    }
    for i in 0..project.workbooks.len() {
        let wb = &project.workbooks[i];
        if !is_fit_sheet(wb) {
            continue;
        }
        let Some(id) = graph_id(wb) else { continue };
        let old = meta(wb, GRAPH_KEY).unwrap_or_default().to_owned();
        let now = project.graph(id).map(|g| g.name.clone());
        if old.is_empty() || now.as_deref() == Some(old.as_str()) {
            continue;
        }
        retarget_fit_sheet(&mut project.workbooks[i], &old, now.as_deref());
    }
}

/// Upgrades fit sheets of older files, which referred to the graph by its index
/// (`Sheet: plot (graph 0, layer:0/plot:0)`) or by its name, to the graph's name and id.
/// Needs the ids of the graphs ([`Project::assign_ids`]).
pub(crate) fn migrate_fit_sheets(project: &mut Project) {
    let graphs: Vec<String> = project.graphs.iter().map(|g| g.name.clone()).collect();
    for wb in &mut project.workbooks {
        if !is_fit_sheet(wb) || meta(wb, GRAPH_KEY).is_some() {
            continue;
        }
        let mut name = None;
        for (key, value) in &mut wb.metadata {
            let Some(at) = value.rfind(" (graph ").filter(|_| key == "source") else {
                continue;
            };
            let rest = &value[at + " (graph ".len()..];
            let Some((index, tail)) = rest.split_once(", layer:") else {
                continue;
            };
            let Ok(index) = index.parse::<usize>() else {
                continue;
            };
            let found = graphs.get(index).cloned();
            let label = found
                .clone()
                .unwrap_or_else(|| format!("{} (deleted)", index + 1));
            *value = format!("{} (graph {label}, layer:{tail}", &value[..at]);
            name = Some(found.unwrap_or_default());
        }
        if let Some(n) = name {
            wb.metadata.push((GRAPH_KEY.into(), n));
        }
    }
    // Files from before graph ids: the id of the graph the sheet names.
    for wb in &mut project.workbooks {
        if !is_fit_sheet(wb) || graph_id(wb).is_some() {
            continue;
        }
        let name = meta(wb, GRAPH_KEY).unwrap_or_default();
        if let Some(g) = project
            .graphs
            .iter()
            .find(|g| !name.is_empty() && g.name == name)
        {
            wb.metadata
                .push((GRAPH_ID_KEY.into(), g.doc.id.to_string()));
        }
    }
}

/// What a fitted curve is called (plot name, legend, result box title): `Gauss fit of B`.
pub fn fit_title(function: &str, data: &str) -> String {
    format!("{function} fit of {data}")
}

/// The palette entry for a curve fitted to plot `data` of a layer with `plots`, added as plot
/// `index`: entry `index` unless its colour is already used in the layer (the data's colour
/// above all), else the next unused entry, else the next entry that differs from the data.
pub(crate) fn curve_palette_index(plots: &[Plot], data: usize, index: usize) -> usize {
    let n = novaplot_plot::PALETTE.len();
    let used: Vec<novaplot_core::Color> = plots.iter().map(Plot::main_color).collect();
    let data_color = plots.get(data).map(Plot::main_color);
    (index..index + n)
        .find(|&i| !used.contains(&novaplot_plot::palette_color(i)))
        .or_else(|| {
            (index..index + n).find(|&i| Some(novaplot_plot::palette_color(i)) != data_color)
        })
        .unwrap_or(index)
}

/// A number with 6 significant digits for messages and reports.
pub fn fmt(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    if !(1e-4..1e6).contains(&v.abs()) {
        return format!("{v:.5e}");
    }
    let decimals = (5 - v.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

pub(crate) fn weighting_label(w: &FitWeighting) -> String {
    match w {
        FitWeighting::None => "none".into(),
        FitWeighting::Instrumental(c) => format!("instrumental (column {c})"),
    }
}

/// What the report and curve sheets need of the fitted function.
pub(crate) struct FnDesc<'a> {
    /// Id as written to the report (`Gauss`, `user:decay`).
    pub id: String,
    /// Formula without `y =`.
    pub formula: String,
    /// Parameter names in order.
    pub names: Vec<String>,
    /// Model values at points `x` for parameters `p`.
    pub curve: Box<CurveFn<'a>>,
}

/// Model values at points `x` for parameters `p`.
pub(crate) type CurveFn<'a> = dyn Fn(&[f64], &[f64]) -> Vec<f64> + 'a;

/// What sets a fit of another method apart in [`Session::add_fit_sheets`].
#[derive(Debug, Clone, Default)]
pub(crate) struct FitExtras {
    /// Undo label (default "Nonlinear fit").
    pub label: Option<&'static str>,
    /// Start of the message, e.g. `"ODR: "`.
    pub prefix: &'static str,
    /// More report metadata.
    pub metadata: Vec<(String, String)>,
    /// Statistics and curve for a nonparametric fit.
    pub nonparametric: Option<Arc<NonparametricFit>>,
}

/// The parameter specs of a fit of function `id` with parameters `info`: `given` checked
/// (count, bounds), or `default()`.
pub(crate) fn checked_specs(
    id: &str,
    info: &[ParamInfo],
    given: Option<&[ParamSpec]>,
    default: impl FnOnce() -> Vec<ParamSpec>,
) -> OpResult<Vec<ParamSpec>> {
    let names: Vec<&str> = info.iter().map(|p| p.name).collect();
    checked_specs_named(id, &names, given, default)
}

/// [`checked_specs`] for a function with parameters `names`.
pub(crate) fn checked_specs_named(
    id: &str,
    names: &[&str],
    given: Option<&[ParamSpec]>,
    default: impl FnOnce() -> Vec<ParamSpec>,
) -> OpResult<Vec<ParamSpec>> {
    let specs = match given {
        Some(p) if p.len() != names.len() => {
            return Err(format!(
                "{id} has {} parameters ({}), but {} were given.",
                names.len(),
                names.join(", "),
                p.len()
            ));
        }
        Some(p) => p.to_vec(),
        None => default(),
    };
    for (&s, &name) in specs.iter().zip(names) {
        validate_fit_parameter(name, s, given.is_some())
            .map_err(|e| format!("The fit failed: {e}"))?;
    }
    Ok(specs)
}

/// Checks a parameter's bounds and finite start. Explicit starts must also lie in the box.
pub fn validate_fit_parameter(name: &str, spec: ParamSpec, check_start: bool) -> OpResult<()> {
    let ParamSpec {
        initial,
        lower,
        upper,
        ..
    } = spec;
    if lower.is_some_and(|x| !x.is_finite()) || upper.is_some_and(|x| !x.is_finite()) {
        return Err(format!(
            "Bounds of parameter {name} must be finite numbers."
        ));
    }
    if let (Some(l), Some(u)) = (lower, upper)
        && l > u
    {
        return Err(format!(
            "The lower bound of parameter {name} ({l}) must not exceed its upper bound ({u})."
        ));
    }
    if !initial.is_finite() {
        return Err(format!("The start value of {name} must be finite."));
    }
    if check_start && (lower.is_some_and(|l| initial < l) || upper.is_some_and(|u| initial > u)) {
        return Err(format!(
            "The start value of {name} must lie within its bounds."
        ));
    }
    Ok(())
}

/// Checks that the points at `x` can determine the free parameters of `specs`.
pub(crate) fn check_points(id: &str, x: &[f64], specs: &[ParamSpec]) -> OpResult<()> {
    let free = specs
        .iter()
        .filter(|s| !s.fixed && (s.lower.is_none() || s.lower != s.upper))
        .count();
    if x.len() <= free {
        return Err(format!(
            "{} usable points are not enough to fit {free} free parameters of {id}.",
            x.len(),
        ));
    }
    // With k different x values the data determine at most k model parameters (all-equal
    // x gave confident-looking nonsense).
    let mut xs = x.to_vec();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    if xs.len() < free {
        return Err(format!(
            "The usable points have only {} different x value(s), not enough to fit {free} free parameters of {id}.",
            xs.len(),
        ));
    }
    Ok(())
}

/// Fails unless the fit converged with a finite χ².
pub(crate) fn check_converged(r: &FitResult) -> OpResult<()> {
    if !r.status.is_converged() {
        return Err(format!(
            "The fit did not converge ({}). Try other start values or fix parameters.",
            r.status
        ));
    }
    if !r.chi2.is_finite() {
        return Err(
            "The fit failed: the residuals are too large to square (χ² is infinite). Rescale the data."
                .into(),
        );
    }
    Ok(())
}

/// Parameter table rows of a fit result.
pub(crate) fn parameters(info: &[ParamInfo], r: &FitResult) -> Vec<FitParameter> {
    let names: Vec<&str> = info.iter().map(|p| p.name).collect();
    parameters_named(&names, r)
}

/// Parameter table rows of a fit result with parameters `names`.
fn parameters_named(names: &[&str], r: &FitResult) -> Vec<FitParameter> {
    let tq = student_t_quantile(0.975, r.dof as f64);
    names
        .iter()
        .enumerate()
        .map(|(j, &name)| {
            let (v, se) = (r.params[j], r.std_errors[j]);
            let estimated = !r.fixed[j] && !r.at_bound[j] && se > 0.0;
            let t = if estimated { v / se } else { f64::NAN };
            FitParameter {
                name: name.into(),
                value: v,
                std_error: se,
                t_value: t,
                prob: if estimated && r.dof > 0 {
                    t_two_sided(t, r.dof as f64)
                } else {
                    f64::NAN
                },
                lcl: if estimated { v - tq * se } else { f64::NAN },
                ucl: if estimated { v + tq * se } else { f64::NAN },
                fixed: r.fixed[j],
            }
        })
        .collect()
}

pub(crate) fn column(short: usize, long: &str, role: ColumnRole, col: Column) -> Column {
    col.with_meta(ColumnMeta {
        short_name: novaplot_io::csv::short_name(short),
        long_name: long.into(),
        role,
        ..ColumnMeta::default()
    })
}

/// Pads `v` with NaN to `n` values.
pub(crate) fn padded(mut v: Vec<f64>, n: usize) -> Vec<f64> {
    v.resize(n, f64::NAN);
    v
}

fn nonparametric_report(fit: &NonparametricFit, r: &FitResult, rmse: f64) -> Vec<Column> {
    let mut stats = vec![
        ("Number of Points", r.n_used as f64),
        ("Residual Sum of Squares", r.rss),
        ("R-Square (COD)", r.r_squared),
        ("RMSE", rmse),
    ];
    if let Some((dof, p)) = fit.effective_dof.zip(fit.smoothing) {
        stats.extend([("Effective Degrees of Freedom", dof), ("Smoothing p", p)]);
    }
    vec![
        column(
            0,
            "Statistic",
            ColumnRole::Label,
            Column::from_text(stats.iter().map(|(s, _)| *s)),
        ),
        column(
            1,
            "Statistic Value",
            ColumnRole::Y,
            Column::from_f64(stats.iter().map(|(_, v)| *v).collect::<Vec<_>>()),
        ),
    ]
}

pub(crate) fn report_columns(params: &[FitParameter], r: &FitResult, rmse: f64) -> Vec<Column> {
    let mut stats = vec![
        ("Number of Points", r.n_used as f64),
        ("Degrees of Freedom", r.dof as f64),
        ("Reduced Chi-Sqr", r.reduced_chi2),
        ("Residual Sum of Squares", r.rss),
        ("R-Square (COD)", r.r_squared),
        ("Adj. R-Square", r.adj_r_squared),
        ("Root-MSE (SD)", rmse),
        ("AIC", r.aic),
        ("BIC", r.bic),
        ("Iterations", r.iterations as f64),
        ("Converged", f64::from(u8::from(r.status.is_converged()))),
    ];
    if r.robust_iterations > 0 {
        stats.push(("Robust Iterations", r.robust_iterations as f64));
    }
    let n = params.len().max(stats.len());
    let num = |f: fn(&FitParameter) -> f64| padded(params.iter().map(f).collect(), n);
    let mut names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
    names.resize(n, String::new());
    let mut stat_names: Vec<String> = stats.iter().map(|(s, _)| (*s).to_owned()).collect();
    stat_names.resize(n, String::new());
    vec![
        column(0, "Parameter", ColumnRole::Label, Column::from_text(names)),
        column(
            1,
            "Value",
            ColumnRole::Y,
            Column::from_f64(num(|p| p.value)),
        ),
        column(
            2,
            "Standard Error",
            ColumnRole::YErr,
            Column::from_f64(num(|p| p.std_error)),
        ),
        column(
            3,
            "t-Value",
            ColumnRole::Y,
            Column::from_f64(num(|p| p.t_value)),
        ),
        column(
            4,
            "Prob>|t|",
            ColumnRole::Y,
            Column::from_f64(num(|p| p.prob)),
        ),
        column(5, "LCL", ColumnRole::Y, Column::from_f64(num(|p| p.lcl))),
        column(6, "UCL", ColumnRole::Y, Column::from_f64(num(|p| p.ucl))),
        column(
            7,
            "Statistic",
            ColumnRole::Label,
            Column::from_text(stat_names),
        ),
        column(
            8,
            "Statistic Value",
            ColumnRole::Y,
            Column::from_f64(padded(stats.iter().map(|(_, v)| *v).collect(), n)),
        ),
    ]
}

fn curve_columns(f: &FnDesc<'_>, data: &FitData, r: &FitResult) -> Vec<Column> {
    let gx = fit_grid(&data.x, CURVE_POINTS);
    let gy: Vec<f64> = (f.curve)(&gx, &r.params);
    let n = CURVE_POINTS.max(data.x.len());
    let mut columns = vec![
        column(0, "X", ColumnRole::X, Column::from_f64(padded(gx, n))),
        column(1, "Fit", ColumnRole::Y, Column::from_f64(padded(gy, n))),
        column(
            2,
            "Data X",
            ColumnRole::X,
            Column::from_f64(padded(data.x.clone(), n)),
        ),
        column(
            3,
            "Residual",
            ColumnRole::Y,
            Column::from_f64(padded(r.residuals.clone(), n)),
        ),
    ];
    if !r.robust_weights.is_empty() {
        columns.push(column(
            4,
            "Robust weight",
            ColumnRole::Y,
            Column::from_f64(padded(r.robust_weights.clone(), n)),
        ));
    }
    columns
}

/// Two-sided tail probability P(|T| ≥ |t|) of Student's t distribution with `dof` degrees
/// of freedom: the regularised incomplete beta function I_{dof/(dof+t²)}(dof/2, 1/2).
pub fn t_two_sided(t: f64, dof: f64) -> f64 {
    if t.is_nan() || dof <= 0.0 {
        return f64::NAN;
    }
    if t.is_infinite() {
        return 0.0;
    }
    incomplete_beta(dof / (dof + t * t), dof / 2.0, 0.5)
}

/// Regularised incomplete beta function I_x(a, b) (continued fraction, Numerical Recipes
/// `betai`).
fn incomplete_beta(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    if x < (a + 1.0) / (a + b + 2.0) {
        ln_front.exp() * beta_cf(x, a, b) / a
    } else {
        1.0 - ln_front.exp() * beta_cf(1.0 - x, b, a) / b
    }
}

/// Continued fraction of the incomplete beta function (modified Lentz).
fn beta_cf(x: f64, a: f64, b: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..300 {
        let m = f64::from(m);
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        d = if d.abs() < TINY { TINY } else { d };
        c = 1.0 + aa / c;
        c = if c.abs() < TINY { TINY } else { c };
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        d = if d.abs() < TINY { TINY } else { d };
        c = 1.0 + aa / c;
        c = if c.abs() < TINY { TINY } else { c };
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// ln Γ(x) for x > 0 (Lanczos approximation, g = 7, n = 9).
fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut s = G[0];
    for (i, g) in G.iter().enumerate().skip(1) {
        s += g / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + s.ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn student_t_tail_reference_values() {
        // Closed forms: Cauchy (dof 1) P = 1 − 2/π·atan|t|; dof 2: P = 1 − |t|/√(2 + t²).
        for t in [0.3, 1.0, 2.5, 7.0] {
            let cauchy = 1.0 - 2.0 / std::f64::consts::PI * f64::atan(t);
            assert!((t_two_sided(t, 1.0) - cauchy).abs() < 1e-12);
            let two = 1.0 - t / (2.0 + t * t).sqrt();
            assert!((t_two_sided(t, 2.0) - two).abs() < 1e-12);
        }
        // Consistent with the quantile of the fit engine (statrs).
        for (p, dof) in [(0.05, 10.0), (0.01, 25.0), (0.3, 4.0), (1e-6, 40.0)] {
            let t = student_t_quantile(1.0 - p / 2.0, dof);
            let got = t_two_sided(t, dof);
            assert!(((got - p) / p).abs() < 1e-6, "p={p} dof={dof}: {got}");
        }
        assert_eq!(t_two_sided(0.0, 5.0), 1.0);
    }

    #[test]
    fn student_t_tail_for_many_degrees_of_freedom() {
        // Fits of 10⁴ … 10⁷ points; consistent with the quantile, and close to the normal
        // tail 2(1 − Φ(t)) (P = 0.0455003 for t = 2, 2.69980e-3 for t = 3).
        for dof in [1e4, 1e5, 1e6, 1e7] {
            for (p, t_normal, p_normal) in
                [(0.05, 2.0, 0.045_500_263_9), (0.001, 3.0, 2.699_796e-3)]
            {
                let t = student_t_quantile(1.0 - p / 2.0, dof);
                let got = t_two_sided(t, dof);
                assert!(((got - p) / p).abs() < 1e-6, "p={p} dof={dof}: {got}");
                if dof >= 1e6 {
                    let near = t_two_sided(t_normal, dof);
                    assert!(
                        ((near - p_normal) / p_normal).abs() < 1e-4,
                        "dof={dof}: {near}"
                    );
                }
            }
        }
    }

    #[test]
    fn ln_gamma_reference() {
        assert!((ln_gamma(0.5) - std::f64::consts::PI.sqrt().ln()).abs() < 1e-13);
        assert!((ln_gamma(10.0) - 362_880f64.ln()).abs() < 1e-12);
    }
}
