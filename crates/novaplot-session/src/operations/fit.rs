//! Curve and surface fitting as an operation (O-3): single, global and XYZ fits from the
//! workbench or MCP have an [`OperationRecord`] and can be
//! changed and re-run like other analyses. In [`Mode::Auto`](super::Mode::Auto) it fits again
//! when its data change.
//!
//! [`FitOp::compute`] runs the fit engine of [`crate::fitting`] and [`crate::fit_modes`] and
//! returns the report sheet `FitNL<k>` (`GlobalFit<k>`) and the curve sheet `FitNLCurve<k>`
//! (`GlobalFitCurve<k>`) exactly as [`Session::fit_plot`] and [`Session::global_fit_plots`]
//! add them; the fitted-curve plots are added by [`FitOp::after_apply`]. The record keeps the
//! last fitted values ([`FitOptions::fitted`]), and a re-run starts from them rather than from
//! the original start values.
//!
//! [`OperationRecord`]: super::OperationRecord

use novaplot_analysis::fit::{ParamSpec, RobustMode};
use novaplot_core::DocId;
use novaplot_core::props::TypeSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::fit_modes::{GlobalFitRequest, global_curve_plots, global_trial};
use crate::fitting::{
    BAND_COLUMNS, FitRequest, FitWeighting, fit_curve_plot, fit_trial, single_fit_sheets,
};
use crate::formulas::ColKey;
use crate::{FitBand, FitControls, OpResult, Project, Session};

mod robust_mode {
    use novaplot_analysis::fit::RobustMode;
    use novaplot_core::props::{PropValue, Value};
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(mode: &RobustMode, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(mode.key())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<RobustMode, D::Error> {
        let key = String::deserialize(d)?;
        RobustMode::from_value(&Value::Choice(key))
            .ok_or_else(|| serde::de::Error::custom("robust must be off, lar or bisquare"))
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static COMPUTATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a fit fits one plot or several at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitKind {
    /// One plot ([`Session::fit_plot`]).
    #[default]
    Single,
    /// Several plots with shared and local parameters ([`Session::global_fit_plots`]).
    Global,
    /// A surface fitted to XYZ data.
    Surface,
}

novaplot_core::choice_enum!(FitKind {
    Single => ("single", "Single plot"),
    Global => ("global", "Global (shared parameters)"),
    Surface => ("surface", "Surface z = f(x, y)"),
});

/// Start value and constraints of one fit parameter, as stored in [`FitOptions::params`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FitParamOptions {
    /// Start value (or the value of a fixed parameter).
    pub initial: f64,
    /// Held at `initial`.
    pub fixed: bool,
    /// Lower bound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lower: Option<f64>,
    /// Upper bound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper: Option<f64>,
}

impl From<ParamSpec> for FitParamOptions {
    fn from(s: ParamSpec) -> Self {
        Self {
            initial: s.initial,
            fixed: s.fixed,
            lower: s.lower,
            upper: s.upper,
        }
    }
}

impl From<FitParamOptions> for ParamSpec {
    fn from(s: FitParamOptions) -> Self {
        ParamSpec {
            initial: s.initial,
            fixed: s.fixed,
            lower: s.lower,
            upper: s.upper,
        }
    }
}

/// Where a kept fit puts its results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitDestination {
    /// The report and curve sheets go into the workbook of the fitted data.
    #[default]
    Book,
    /// The report and curve sheets go into a new workbook.
    NewBook,
    /// The fitted value and the residual of each row are added as columns at the end of the
    /// data's sheet (single fit); the report and curve sheets go into the data's workbook.
    DataSheet,
}

novaplot_core::choice_enum!(FitDestination {
    Book => ("book", "Sheets in the data's book"),
    NewBook => ("new_book", "New book"),
    DataSheet => ("data_sheet", "Columns in the data sheet"),
});

/// Options of [`FitOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FitOptions {
    /// Library function id (`Gauss`) or user function (`user:<id>`).
    pub function: String,
    /// One plot or a global fit of several.
    pub mode: FitKind,
    /// The graph of the fitted plots; `None`: the first plot of the input column.
    pub graph: Option<DocId>,
    /// The fitted plots as `[layer, plot]` of the graph (one for a single fit).
    pub plots: Vec<[usize; 2]>,
    /// Start values and constraints per parameter; empty: automatic guesses with the
    /// function's default bounds.
    pub params: Vec<FitParamOptions>,
    /// Global fit: per parameter, shared by all datasets.
    pub shared: Vec<bool>,
    /// Surface Z column override. Empty uses the plotted Z or the first input column.
    pub z_column: String,
    /// Nodes per axis of the fitted surface grid (zero uses the library default).
    pub grid: i64,
    /// Also draw contours of the fitted surface and residuals.
    pub contour: bool,
    /// Instrumental weighting: the σ column (short name) of the plot's worksheet; empty: no
    /// weighting.
    pub weighting: String,
    /// Only points with X at or above this value are fitted.
    pub x_min: Option<f64>,
    /// Only points with X at or below this value are fitted.
    pub x_max: Option<f64>,
    /// Draw the fitted curve in the plot's layer.
    pub curve_plot: bool,
    /// Single fit: the curve sheet also holds the residuals (Data X, Residual).
    pub residuals: bool,
    /// The fitted values of the last run (one per parameter; global fit: those of the first
    /// dataset); a re-run starts the free parameters from them. Empty: start from `params`.
    pub fitted: Vec<f64>,
    /// State of the fitted function needed to evaluate it between the plotted samples.
    pub evaluation_model: Json,
    /// Smoothing parameter. Empty chooses it from the data.
    pub smoothing: Option<f64>,
    /// Use standardized X for polynomial coefficients.
    pub center_scale: bool,
    /// Solver stopping criteria for single-curve fits.
    pub solver: FitControls,
    /// Residual reweighting.
    #[serde(with = "robust_mode")]
    pub robust: RobustMode,
    /// Interval shown with the fit.
    pub band: FitBand,
    /// Coverage probability strictly between 0 and 1.
    pub band_level: f64,
    /// Use simultaneous coverage.
    pub band_simultaneous: bool,
    /// Source points omitted from the fit.
    pub excluded: Vec<usize>,
    /// Single-curve comparison settings, including the row name.
    pub comparison: crate::fit_compare::FitComparison,
    /// Where the results go: sheets in the data's book, a new book, or (single fit) also
    /// columns of fitted values and residuals in the data sheet.
    pub destination: FitDestination,
}

impl Default for FitOptions {
    fn default() -> Self {
        Self {
            function: "Gauss".into(),
            mode: FitKind::Single,
            graph: None,
            plots: Vec::new(),
            params: Vec::new(),
            shared: Vec::new(),
            z_column: String::new(),
            grid: crate::SURFACE_GRID as i64,
            contour: false,
            weighting: String::new(),
            x_min: None,
            x_max: None,
            curve_plot: true,
            residuals: true,
            fitted: Vec::new(),
            evaluation_model: Json::Null,
            smoothing: None,
            center_scale: false,
            solver: FitControls::default(),
            robust: RobustMode::Off,
            band: FitBand::None,
            band_level: 0.95,
            band_simultaneous: false,
            excluded: Vec::new(),
            comparison: Default::default(),
            destination: FitDestination::Book,
        }
    }
}

novaplot_core::inspectable!(FitOptions, "Curve fit", "Options of fitting a function to plotted data.", {
    essentials ["function", "mode", "weighting", "x_min", "x_max", "curve_plot", "residuals", "destination"]
    props {
        function: "Function", "Model id (Gauss, Lorentz, SmoothingSpline, …) or a user function of the project as user:<id>.", section = Data;
        mode: "Mode", "Fit one curve, several datasets with shared parameters, or a surface to XYZ data.", section = Data;
        z_column: "Z column", "Surface response column. Empty uses the plotted Z or the first input column.", section = Advanced;
        grid: "Grid nodes per axis", "Resolution of the fitted surface along X and Y.", section = Advanced;
        contour: "Contour graphs", "Draw contours of the fitted surface and residuals when keeping the fit.", section = Advanced;
        weighting: "Weighting column", "Instrumental weighting: the column of the plot's worksheet that holds σ of each point (weight 1/σ²); empty: all points weigh the same.", section = Data;
        x_min: "X from", "Only points with X at or above this value are fitted; empty: no lower limit.", section = Data;
        x_max: "X to", "Only points with X at or below this value are fitted; empty: no upper limit.", section = Data;
        curve_plot: "Draw fitted curve", "Adds the fitted curve to the layer of the fitted plot.", section = Data;
        residuals: "Residuals", "The curve sheet also holds the residuals (data − fit) at the data's X (single fit).", section = Data;
        destination: "Results go to", "Where the report and curve sheets go: the workbook of the data or a new workbook. \"Columns in the data sheet\" also adds the fitted value and the residual of each row at the end of the data's sheet (single fit; the sheets go into the data's workbook).", section = Data;
        smoothing: "Smoothing p", "Smoothing spline parameter from 0 (weighted line) to 1 (interpolate). The default is 1/(1 + h³/6), where h is the mean spacing of distinct X values.", section = Advanced;
        center_scale: "Center and scale", "Fit polynomial coefficients in z = (x − mean)/std.", section = Advanced;
        robust: "Robust fitting", "LAR and Bisquare reduce the influence of points with large residuals.", section = Advanced;
        band: "Band", "Confidence describes the estimated curve. Prediction includes the spread of a new observation.", section = Advanced;
        band_level: "Band level", "Coverage probability, for example 0.95 for 95 percent.", section = Advanced;
        band_simultaneous: "Simultaneous coverage", "Use a simultaneous interval across the curve instead of a separate interval at each X.", section = Advanced;
    }
    children { solver => "solver", comparison => "comparison" }
    lists {}
});

impl FitOptions {
    /// The options of a single fit of `request` to plot `plot` of layer `layer` of graph
    /// `graph`.
    pub fn single(graph: DocId, layer: usize, plot: usize, request: &FitRequest) -> Self {
        let (x_min, x_max) = request
            .x_range
            .map_or((None, None), |(a, b)| (Some(a), Some(b)));
        Self {
            function: request.function.clone(),
            graph: Some(graph),
            plots: vec![[layer, plot]],
            params: request.params.iter().flatten().map(|&s| s.into()).collect(),
            weighting: match &request.weights {
                FitWeighting::None => String::new(),
                FitWeighting::Instrumental(c) => c.clone(),
            },
            x_min,
            x_max,
            smoothing: request.smoothing,
            center_scale: request.center_scale,
            solver: request.solver,
            robust: request.robust,
            band: request.band,
            band_level: request.band_level,
            band_simultaneous: request.band_simultaneous,
            excluded: request.excluded.clone(),
            comparison: request.comparison.clone(),
            ..Self::default()
        }
    }

    /// The options of the global fit `request` to plots of graph `graph`.
    pub fn global(graph: DocId, request: &GlobalFitRequest) -> Self {
        let (x_min, x_max) = request
            .x_range
            .map_or((None, None), |(a, b)| (Some(a), Some(b)));
        Self {
            function: request.function.clone(),
            mode: FitKind::Global,
            graph: Some(graph),
            plots: request.plots.iter().map(|&(l, p)| [l, p]).collect(),
            params: request.params.iter().flatten().map(|&s| s.into()).collect(),
            shared: request.shared.clone(),
            x_min,
            x_max,
            ..Self::default()
        }
    }

    /// Resolves the selected surface source against the current project.
    pub(crate) fn surface_source(
        &self,
        project: &Project,
        inputs: &Inputs,
    ) -> OpResult<crate::SurfaceSource> {
        if self.z_column.is_empty() && self.graph.is_some() {
            let (graph, plots) = self.target(project, inputs)?;
            let (layer, plot) = plots[0];
            return Ok(crate::SurfaceSource::Plot { graph, layer, plot });
        }
        let book = project
            .sheet_pos(inputs.sheet)
            .ok_or("The surface worksheet no longer exists.")?;
        let name = if self.z_column.is_empty() {
            inputs
                .columns
                .first()
                .ok_or("A surface fit needs a Z column.")?
        } else {
            &self.z_column
        };
        let z = project.workbooks[book]
            .columns
            .iter()
            .position(|c| &c.meta.short_name == name)
            .ok_or_else(|| format!("There is no Z column '{name}'."))?;
        Ok(crate::SurfaceSource::Columns { book, z })
    }

    /// The surface function and its constraints and output options.
    pub fn surface_request(&self) -> crate::SurfaceFitRequest {
        crate::SurfaceFitRequest {
            function: self.function.clone(),
            params: self.specs(),
            grid: self.grid.clamp(0, 1000) as usize,
            contour: self.contour,
        }
    }

    /// The X range of the fit, if limited.
    fn x_range(&self) -> Option<(f64, f64)> {
        match (self.x_min, self.x_max) {
            (None, None) => None,
            (a, b) => Some((a.unwrap_or(f64::NEG_INFINITY), b.unwrap_or(f64::INFINITY))),
        }
    }

    /// The given start values and constraints, if any.
    fn specs(&self) -> Option<Vec<ParamSpec>> {
        (!self.params.is_empty()).then(|| self.params.iter().map(|&p| p.into()).collect())
    }

    /// The request of a single fit (start values as given, not the fitted ones).
    pub fn request(&self) -> FitRequest {
        FitRequest {
            function: self.function.clone(),
            params: self.specs(),
            weights: if self.weighting.is_empty() {
                FitWeighting::None
            } else {
                FitWeighting::Instrumental(self.weighting.clone())
            },
            x_range: self.x_range(),
            smoothing: self.smoothing,
            center_scale: self.center_scale,
            solver: self.solver,
            robust: self.robust,
            band: self.band,
            band_level: self.band_level,
            band_simultaneous: self.band_simultaneous,
            excluded: self.excluded.clone(),
            comparison: self.comparison.clone(),
        }
    }

    /// The request of a global fit of `plots` (layer, plot).
    fn global_request(&self, plots: &[(usize, usize)]) -> GlobalFitRequest {
        GlobalFitRequest {
            function: self.function.clone(),
            plots: plots.to_vec(),
            shared: self.shared.clone(),
            params: self.specs(),
            x_range: self.x_range(),
        }
    }

    /// The graph (index) and the plots (layer, plot) to fit: those named, or else the first
    /// plot of a graph that shows the first input column.
    pub(super) fn target(
        &self,
        project: &Project,
        inputs: &Inputs,
    ) -> OpResult<(usize, Vec<(usize, usize)>)> {
        if let Some(id) = self.graph {
            let g = project
                .graph_pos(id)
                .ok_or("The graph of this fit no longer exists.")?;
            if self.plots.is_empty() {
                return Err("The fit names no plot ('plots': [[layer, plot]]).".into());
            }
            return Ok((g, self.plots.iter().map(|p| (p[0], p[1])).collect()));
        }
        if self.mode == FitKind::Global {
            return Err("A global fit needs 'graph' and 'plots'.".into());
        }
        let (wb, cols, _) = inputs.resolve(project)?;
        let book = project.sheet_pos(inputs.sheet);
        let y = &wb.columns[cols[0]].meta.short_name;
        for (gi, g) in project.graphs.iter().enumerate() {
            for (li, l) in g.layers.iter().enumerate() {
                for (pi, p) in l.plots.iter().enumerate() {
                    if &p.y_column == y && project.source_index(&p.source) == book {
                        return Ok((gi, vec![(li, pi)]));
                    }
                }
            }
        }
        Err(format!(
            "No graph plots column {y} of {}: plot it first, or name the plot with 'graph' and 'plots'.",
            wb.name
        ))
    }
}

impl Session {
    /// Applies a prepared workbench result, replacing the original record when editing a fit.
    pub(crate) fn apply_kept_fit(
        &mut self,
        record: Option<usize>,
        inputs: Inputs,
        options: Json,
        output: Output,
    ) -> OpResult<OpOutcome> {
        let Some(i) = record else {
            return self.apply_output("fit", inputs, options, output);
        };
        if self.project.operations[i].inputs == inputs {
            return self.apply_rerun(i, options, output);
        }
        self.group("Change fit inputs", |s| {
            s.transact("Change fit inputs", None, |s| {
                s.project.operations[i].inputs = inputs;
                Ok(())
            })?;
            s.apply_rerun(i, options, output)
        })
    }
}

/// The fitted values in report sheet `report` of a fit in mode `global`.
fn fitted_values(report: &crate::Workbook, global: bool) -> Vec<f64> {
    if global {
        // Dataset, then value and error per parameter, then N, χ², R², Statistic, Value.
        let n = report.columns.len().saturating_sub(6) / 2;
        (0..n)
            .map(|j| {
                report.columns[1 + 2 * j]
                    .to_f64_vec()
                    .first()
                    .copied()
                    .unwrap_or(f64::NAN)
            })
            .collect()
    } else {
        // The Value column, padded with NaN below the parameters.
        report.columns.get(1).map_or_else(Vec::new, |c| {
            c.to_f64_vec()
                .into_iter()
                .take_while(|v| v.is_finite())
                .collect()
        })
    }
}

fn band_columns(sheet: &crate::Workbook) -> Option<[String; 2]> {
    let short = |name| {
        sheet
            .columns
            .iter()
            .find(|c| c.meta.long_name == name)
            .map(|c| c.meta.short_name.clone())
    };
    Some([short(BAND_COLUMNS[0])?, short(BAND_COLUMNS[1])?])
}

fn set_band(plot: &mut novaplot_plot::Plot, [lower, upper]: [String; 2]) {
    plot.errors.style = novaplot_plot::ErrorStyle::Band;
    plot.errors.y_minus_column = lower;
    plot.errors.y_column = upper;
}

/// Fits a library or user function to a plot (or several, globally) and adds the report
/// sheet, the curve sheet and the fitted-curve plot ([`Session::fit_plot`],
/// [`Session::global_fit_plots`]).
pub struct FitOp;

impl Operation for FitOp {
    fn id(&self) -> &'static str {
        "fit"
    }
    fn label(&self) -> &'static str {
        "Curve fit"
    }
    fn description(&self) -> &'static str {
        "Fit a single curve, a set of plots with shared parameters, or a surface to XYZ data. Record the report and fitted curves or grid so they update with the source data."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(FitOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<FitOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let mode = options
            .get("mode")
            .and_then(Json::as_str)
            .unwrap_or("single");
        match key {
            "smoothing" => {
                mode == "single"
                    && options["function"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case("SmoothingSpline"))
            }
            "center_scale" => {
                mode == "single"
                    && options["function"]
                        .as_str()
                        .and_then(crate::fit_workbench::polynomial_degree)
                        .is_some()
            }
            "weighting" | "residuals" | "band" => mode == "single",
            "robust" => {
                mode == "single"
                    && options["function"]
                        .as_str()
                        .and_then(novaplot_analysis::fit::nonparametric::NonparametricKind::from_id)
                        .is_none()
            }
            "band_level" | "band_simultaneous" => {
                mode == "single"
                    && matches!(options["band"].as_str(), Some("confidence" | "prediction"))
            }
            "x_min" | "x_max" | "curve_plot" => mode != "surface",
            "z_column" | "grid" | "contour" => mode == "surface",
            _ => true,
        }
    }
    fn undo_label(&self, options: &Json) -> String {
        match options.get("mode").and_then(Json::as_str) {
            Some("global") => "Global fit",
            Some("surface") => "Surface fit",
            _ => "Nonlinear fit",
        }
        .into()
    }
    /// Every column the fitted plots draw (X, Y, error and label columns, also from other
    /// sheets), so the fit follows an X column of another sheet and the datasets of a global
    /// fit over several sheets.
    fn watched(&self, project: &Project, inputs: &Inputs, options: &Json) -> Vec<ColKey> {
        let Ok(o) = read_options::<FitOptions>(options) else {
            return Vec::new();
        };
        if o.mode == FitKind::Surface
            && let Ok(source @ crate::SurfaceSource::Columns { .. }) =
                o.surface_source(project, inputs)
        {
            return crate::fit_modes::surface_options(project, &source, &o.surface_request())
                .map(|(i, _)| i.keys(project))
                .unwrap_or_default();
        }
        let Ok((g, plots)) = o.target(project, inputs) else {
            return Vec::new();
        };
        let mut targets: Vec<_> = plots.into_iter().map(|(l, p)| (g, l, p)).collect();
        if o.mode == FitKind::Single
            && let crate::fit_compare::ValidationSource::Plot { target } = o.comparison.validation
            && let Some(g) = project.graph_pos(target.graph)
        {
            targets.push((g, target.layer, target.plot));
        }
        let mut keys = Vec::new();
        for (g, l, p) in targets {
            let Some(plot) = project.graphs[g]
                .layers
                .get(l)
                .and_then(|ly| ly.plots.get(p))
            else {
                continue;
            };
            for (_, sheet, column) in plot.data_refs() {
                let key = ColKey::new(crate::grouping::base_sheet(sheet), column);
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        keys
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        self.compute_with(project, inputs, options, &Default::default())
    }
    fn compute_with(
        &self,
        project: &Project,
        inputs: &Inputs,
        options: &Json,
        progress: &crate::jobs::Progress,
    ) -> OpResult<Output> {
        progress.check()?;
        #[cfg(test)]
        COMPUTATIONS.set(COMPUTATIONS.get() + 1);
        let o = read_options::<FitOptions>(options)?;
        if o.mode != FitKind::Single && (o.center_scale || o.smoothing.is_some()) {
            return Err(
                "Centering and scaling or smoothing are available in single-curve mode.".into(),
            );
        }
        if o.mode == FitKind::Surface {
            let source = o.surface_source(project, inputs)?;
            return progress.analysis(0.0, 1.0, |p| {
                crate::fit_modes::surface_trial(
                    project,
                    &source,
                    &o.surface_request(),
                    &o.fitted,
                    Some(p),
                )
                .map(|trial| trial.output)
            });
        }
        let (g, plots) = o.target(project, inputs)?;
        let (report, mut curve, message, columns) = match o.mode {
            FitKind::Surface => unreachable!(),
            FitKind::Single => {
                let (l, p) = plots[0];
                let trial = progress.analysis(0.0, 1.0, |progress| {
                    fit_trial(project, g, l, p, &o.request(), &o.fitted, Some(progress))
                })?;
                let s = single_fit_sheets(project, g, l, p, &trial)?;
                let columns = if o.destination == FitDestination::DataSheet {
                    crate::fitting::fit_value_columns(project, g, l, p, &trial)?
                } else {
                    Vec::new()
                };
                (s.report, s.curve, s.message, columns)
            }
            FitKind::Global => {
                let t = progress.analysis(0.0, 1.0, |p| {
                    global_trial(project, g, &o.global_request(&plots), &o.fitted, Some(p))
                })?;
                (t.report, t.curve, t.message, Vec::new())
            }
        };
        if o.mode == FitKind::Single && !o.residuals {
            curve.columns.retain(|c| match c.meta.long_name.as_str() {
                "Residual" => false,
                "Data X" => o.robust != RobustMode::Off,
                _ => true,
            });
        }
        Ok(Output {
            columns,
            sheets: vec![report, curve],
            message,
            warnings: Vec::new(),
        })
    }
    fn append_columns(&self, _options: &Json) -> bool {
        true
    }
    fn new_book(&self, options: &Json) -> Option<&'static str> {
        (read_options::<FitOptions>(options)
            .is_ok_and(|o| o.destination == FitDestination::NewBook))
        .then_some("Fit")
    }
    fn recorded_options(&self, mut options: Json, output: &mut Output) -> Json {
        let Some(report) = output.sheets.first() else {
            return options;
        };
        let global = options.get("mode").and_then(Json::as_str) == Some("global");
        let fitted = if options["function"]
            .as_str()
            .and_then(novaplot_analysis::fit::nonparametric::NonparametricKind::from_id)
            .is_some()
        {
            serde_json::json!([])
        } else {
            serde_json::to_value(fitted_values(report, global)).unwrap_or_default()
        };
        match &mut options {
            Json::Object(map) => {
                map.insert("fitted".into(), fitted);
            }
            Json::Null => options = serde_json::json!({ "fitted": fitted }),
            _ => {}
        }
        if let Some(curve) = output.sheets.get_mut(1)
            && let Some(index) = curve
                .metadata
                .iter()
                .position(|(key, _)| key == super::fit_evaluate::MODEL_KEY)
        {
            let (_, state) = curve.metadata.remove(index);
            options["evaluation_model"] =
                serde_json::from_str(&state).expect("serialized fit model");
        }
        options
    }
    fn after_rerun(&self, project: &mut Project, previous: &super::OperationRecord) {
        let Ok(o) = read_options::<FitOptions>(&previous.options) else {
            return;
        };
        if o.mode != FitKind::Single {
            return;
        }
        let Some(sheet) = previous
            .output_sheets
            .get(1)
            .and_then(|&id| project.sheet_pos(id))
        else {
            return;
        };
        let sheet = &project.workbooks[sheet];
        let band = band_columns(sheet);
        for plot in project
            .graphs
            .iter_mut()
            .flat_map(|g| &mut g.layers)
            .flat_map(|l| &mut l.plots)
        {
            if plot.source == sheet.name && plot.x_column == "A" && plot.y_column == "B" {
                if let Some(band) = &band {
                    set_band(plot, band.clone());
                } else if o.band != FitBand::None
                    && plot.errors.style == novaplot_plot::ErrorStyle::Band
                {
                    plot.errors.y_column.clear();
                    plot.errors.y_minus_column.clear();
                }
            }
        }
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let o = read_options::<FitOptions>(options)?;
        let (Some(&report), Some(&curve)) = (outcome.sheets.first(), outcome.sheets.get(1)) else {
            return Ok(());
        };
        let active = (session.active_graph, session.active_book);
        // The active workbook stays on its sheet.
        if let Some(b) = session.active_book.filter(|&b| b >= report) {
            session.active_book = Some(b + outcome.sheets.len());
        }
        if o.mode == FitKind::Surface {
            if o.contour {
                return crate::fit_modes::surface_contours(session, curve, outcome.sheets[2])
                    .inspect_err(|_| {
                        (session.active_graph, session.active_book) = active;
                    });
            }
            return Ok(());
        }
        if !o.curve_plot {
            return Ok(());
        }
        let inputs = session.project.operations[outcome.record].inputs.clone();
        let (g, plots) = o.target(&session.project, &inputs)?;
        let p = &session.project;
        let function = p.workbooks[report]
            .metadata
            .iter()
            .find(|(k, _)| k == "function")
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| o.function.clone());
        let curve_wb = &p.workbooks[curve];
        let new: Vec<(usize, novaplot_plot::Plot)> = match o.mode {
            FitKind::Surface => unreachable!(),
            FitKind::Single => {
                let (l, i) = plots[0];
                let mut plot = fit_curve_plot(p, g, l, i, &curve_wb.name, &function);
                if let Some(band) = band_columns(curve_wb) {
                    set_band(&mut plot, band);
                }
                vec![(l, plot)]
            }
            FitKind::Global => {
                global_curve_plots(p, g, &plots, curve_wb, &curve_wb.name, &function)
            }
        };
        for (l, plot) in new {
            session.project.graphs[g].layers[l].plots.push(plot);
        }
        Ok(())
    }
}
