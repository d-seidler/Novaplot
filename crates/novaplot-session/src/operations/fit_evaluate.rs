//! Evaluate the model of a recorded fit, with the fit's curve sheet as the dependency.

use novaplot_analysis::calculus::{Extrapolation, Interpolant};
use novaplot_analysis::fit::evaluate::{brent, derivative, integral, roots};
use novaplot_analysis::fit::nonparametric::NonparametricKind;
use novaplot_analysis::fit::{BandFit, band_widths, student_t_quantile};
use novaplot_analysis::library::ParamUnit;
use novaplot_core::{DocId, props::TypeSchema};
use novaplot_data::{Column, ColumnRole};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{
    FitKind, FitOptions, Inputs, OpOutcome, Operation, OperationRecord, Output, read_options,
    schema_of,
};
use crate::fit_modes::{ModeFunction, mode_function};
use crate::fitting::{XScale, column, fit_data_of, fit_trial, scale_x};
use crate::user_functions::{UserFunctionEntry, user_function_id};
use crate::{ColKey, FitBand, FitTrial, OpResult, Project, Session, Workbook};

pub(super) const MODEL_KEY: &str = "evaluation model";
const MAX_POINTS: usize = 100_000;

#[cfg(test)]
#[path = "tests_fit_evaluate.rs"]
mod tests;

/// Which calculation to perform on the fitted function.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationKind {
    /// Fitted Y at each X.
    #[default]
    Value,
    /// First derivative at each X.
    FirstDerivative,
    /// Second derivative at each X.
    SecondDerivative,
    /// Integrate from a fixed lower bound to each X.
    Integral,
    /// Integrate between successive X values.
    Between,
    /// Solve for X at each supplied Y.
    Inverse,
}

novaplot_core::choice_enum!(EvaluationKind {
    Value => ("value", "Value"),
    FirstDerivative => ("first_derivative", "First derivative"),
    SecondDerivative => ("second_derivative", "Second derivative"),
    Integral => ("integral", "Integral from a"),
    Between => ("between", "Integral between X values"),
    Inverse => ("inverse", "Inverse (X for Y)"),
});

/// Where to take the X values (or the Y targets for an inverse calculation).
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum EvaluationPoints {
    /// Values from a worksheet column, in row order, omitting missing and masked rows.
    Column {
        /// Stable worksheet id.
        sheet: DocId,
        /// Short column name.
        column: String,
    },
    /// Explicit values in the requested order.
    List {
        /// The supplied values.
        values: Vec<f64>,
    },
    /// Equally spaced values including both endpoints when n is greater than one.
    Range {
        /// First value.
        start: f64,
        /// Last value.
        stop: f64,
        /// Number of values.
        n: usize,
    },
}

/// Settings kept with an evaluation sheet.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EvaluationOptions {
    /// The fitted curve worksheet of the source fit, as a stable project id.
    pub fit: DocId,
    /// Dataset within the fit (zero based).
    pub dataset: usize,
    /// X values, or Y targets for an inverse calculation.
    pub points: EvaluationPoints,
    /// Calculation to perform.
    pub kind: EvaluationKind,
    /// Fixed lower limit of integration.
    pub from: f64,
    /// Include the fit's chosen band when evaluating values.
    pub band: bool,
}

impl Default for EvaluationOptions {
    fn default() -> Self {
        Self {
            fit: DocId::default(),
            dataset: 0,
            points: EvaluationPoints::List { values: vec![0.0] },
            kind: EvaluationKind::Value,
            from: 0.0,
            band: false,
        }
    }
}

novaplot_core::inspectable!(EvaluationOptions, "Evaluate fit", "Evaluate a fitted curve.", {
    essentials ["kind", "from", "band"]
    props {
        kind: "Calculation", "Evaluate the fitted function, a derivative, an integral or its inverse.", section = Data;
        from: "From a", "Lower bound of each integral from a.", section = Data;
        band: "Include band", "Include the fit's confidence or prediction limits for the fitted values.", section = Data;
    }
    children {}
    lists {}
});

/// The fit to evaluate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluationTarget {
    /// A kept fit, named by its fitted curve sheet id.
    Kept(DocId),
    /// A single-curve workbench row, which is kept when the evaluation is applied.
    Row(usize),
    /// A global workbench row, which is kept when the evaluation is applied.
    GlobalRow(usize),
}

/// The recorded evaluation operation.
pub struct EvaluateFitOp;

impl Operation for EvaluateFitOp {
    fn id(&self) -> &'static str {
        "fit.evaluate"
    }
    fn label(&self) -> &'static str {
        "Evaluate fit"
    }
    fn description(&self) -> &'static str {
        "Evaluate a fitted function, its derivatives, integral or inverse and record the result as a worksheet."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(EvaluationOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<EvaluationOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        match key {
            "from" => options["kind"] == "integral",
            "band" => options["kind"] == "value",
            _ => true,
        }
    }
    fn watched(&self, project: &Project, _: &Inputs, options: &Json) -> Vec<ColKey> {
        let Ok(o) = read_options::<EvaluationOptions>(options) else {
            return Vec::new();
        };
        let mut keys = Vec::new();
        if let Some(curve) = project.sheet(o.fit) {
            keys.extend(
                curve
                    .columns
                    .iter()
                    .take(2)
                    .map(|c| ColKey::new(&curve.name, &c.meta.short_name)),
            );
        }
        if let EvaluationPoints::Column { sheet, column } = &o.points
            && let Some(wb) = project.sheet(*sheet)
        {
            keys.push(ColKey::new(&wb.name, column));
        }
        keys
    }
    fn compute(&self, project: &Project, _: &Inputs, options: &Json) -> OpResult<Output> {
        let options: EvaluationOptions = read_options(options)?;
        let record = fit_record(project, options.fit)?;
        let curve = project
            .sheet(options.fit)
            .ok_or("The fitted curve worksheet was deleted.")?;
        let fit: FitOptions = read_options(&record.options)?;
        let points = sample_points(project, &options.points)?;
        let x = curve
            .columns
            .get(2 * options.dataset)
            .ok_or("The fit has no such dataset.")?;
        let y = curve
            .columns
            .get(2 * options.dataset + 1)
            .ok_or("The fit has no such dataset.")?;
        let data = model_data(project, record, &fit, x, options.dataset)?;
        let evaluator = Evaluator::new(project, &fit.function, &data)?;
        make_output(
            &evaluator,
            &fit,
            &options,
            &points,
            [&x.meta.units, &y.meta.units],
        )
    }
}

fn fit_record(project: &Project, curve: DocId) -> OpResult<&OperationRecord> {
    project
        .operations
        .iter()
        .find(|r| r.op == "fit" && r.output_sheets.get(1) == Some(&curve))
        .ok_or_else(|| "The recorded fit of this curve no longer exists.".into())
}

/// Whether a provenance record represents a fitted 1-D function.
pub fn can_evaluate(record: &OperationRecord) -> bool {
    record.op == "fit" && record.output_sheets.len() >= 2 && record.options["mode"] != "surface"
}

impl Session {
    /// The kept fit and dataset of the selected graph curve.
    pub fn selected_fit_evaluation(&self) -> Option<(EvaluationTarget, usize)> {
        let (g, l, p) = self.selected_plot()?;
        self.project.fit_evaluation_of_plot(g, l, p)
    }

    /// The evaluation target tied to a kept fit record, if it makes a 1-D curve.
    pub fn fit_evaluation_target(&self, record: usize) -> Option<EvaluationTarget> {
        let r = self
            .project
            .operations
            .get(record)
            .filter(|r| can_evaluate(r))?;
        Some(EvaluationTarget::Kept(r.output_sheets[1]))
    }

    /// Evaluates a kept fit or keeps and evaluates a workbench row, as one undo step.
    pub fn evaluate_fit(
        &mut self,
        target: EvaluationTarget,
        mut options: EvaluationOptions,
    ) -> OpResult<OpOutcome> {
        self.group("Evaluate fit", |s| {
            options.fit = match target {
                EvaluationTarget::Kept(curve) => curve,
                EvaluationTarget::Row(row) => {
                    let (g, l, p) = s.workbench_target()?;
                    let trial = s
                        .fit_workbench
                        .as_ref()
                        .and_then(|w| w.rows.get(row))
                        .cloned()
                        .ok_or_else(|| format!("The table of fits has no row {row}."))?;
                    let kept = s.fit_commit(g, l, p, &trial)?;
                    s.project.workbooks[kept.curve_sheet].doc.id
                }
                EvaluationTarget::GlobalRow(row) => {
                    let trial = s
                        .fit_workbench
                        .as_ref()
                        .and_then(|w| w.mode_rows.get(row))
                        .filter(|t| t.options.mode == FitKind::Global)
                        .ok_or_else(|| format!("The table of global fits has no row {row}."))?;
                    let kept = s.apply_output(
                        "fit",
                        trial.inputs.clone(),
                        serde_json::to_value(&trial.options).map_err(|e| e.to_string())?,
                        trial.output.clone(),
                    )?;
                    s.project.workbooks[kept.sheets[1]].doc.id
                }
            };
            let record = fit_record(&s.project, options.fit)?;
            if !can_evaluate(record) {
                return Err("Choose a one-dimensional fit to evaluate.".into());
            }
            let inputs = Inputs {
                range: None,
                ..record.inputs.clone()
            };
            let options = serde_json::to_value(options).map_err(|e| e.to_string())?;
            s.run_operation("fit.evaluate", inputs, options)
        })
    }
}

impl Project {
    /// The kept fit and dataset represented by this plotted fit curve.
    pub fn fit_evaluation_of_plot(
        &self,
        g: usize,
        l: usize,
        p: usize,
    ) -> Option<(EvaluationTarget, usize)> {
        let plot = self.graphs.get(g)?.layers.get(l)?.plots.get(p)?;
        let curve = self.source_sheet(&plot.source)?;
        let r = fit_record(self, curve.doc.id)
            .ok()
            .filter(|r| can_evaluate(r))?;
        let dataset = if r.options["mode"] == "global" {
            curve
                .columns
                .iter()
                .skip(1)
                .step_by(2)
                .position(|c| c.meta.short_name == plot.y_column)?
        } else {
            0
        };
        Some((EvaluationTarget::Kept(curve.doc.id), dataset))
    }
}

fn sample_points(project: &Project, source: &EvaluationPoints) -> OpResult<Vec<f64>> {
    let points = match source {
        EvaluationPoints::Column { sheet, column } => {
            let wb = project
                .sheet(*sheet)
                .ok_or("The evaluation inputs worksheet was deleted.")?;
            project
                .source_values(&wb.name, column)
                .ok_or_else(|| format!("Worksheet {} has no column {column}.", wb.name))?
                .into_iter()
                .filter(|x| x.is_finite())
                .collect()
        }
        EvaluationPoints::List { values } => values.clone(),
        EvaluationPoints::Range { start, stop, n } => {
            if !(1..=MAX_POINTS).contains(n) || !start.is_finite() || !stop.is_finite() {
                return Err(format!(
                    "Enter finite range endpoints and a count from 1 to {MAX_POINTS}."
                ));
            }
            (0..*n)
                .map(|i| {
                    let t = i as f64 / (n - 1).max(1) as f64;
                    (1.0 - t) * start + t * stop
                })
                .collect()
        }
    };
    if points.is_empty() || points.len() > MAX_POINTS || points.iter().any(|x| !x.is_finite()) {
        return Err(format!("Enter from 1 to {MAX_POINTS} finite values."));
    }
    Ok(points)
}

#[derive(Default, Serialize, Deserialize)]
struct ModelData {
    domain: [f64; 2],
    params: Vec<f64>,
    scale: Option<[f64; 2]>,
    knots: Option<[Vec<f64>; 2]>,
    covariance: Vec<Option<f64>>,
    dof: usize,
    estimated: usize,
    noise: Option<f64>,
    spline_error: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_function: Option<UserFunctionEntry>,
}

impl ModelData {
    fn from_trial(trial: &FitTrial) -> Self {
        use novaplot_analysis::fit::{UserFunction, UserParam};
        let r = &trial.result;
        let (knots, spline_error) = trial.nonparametric.as_ref().map_or((None, None), |f| {
            let curve = f.curve();
            let error = f
                .effective_dof
                .filter(|&d| d < r.n_used as f64)
                .map(|d| (r.rss / (r.n_used as f64 - d)).sqrt());
            (Some([curve.x().to_vec(), curve.y().to_vec()]), error)
        });
        Self {
            domain: trial.domain,
            params: r.params.clone(),
            scale: trial.x_scale.map(|s| [s.mean, s.std]),
            knots,
            covariance: r
                .covariance
                .iter()
                .map(|&v| v.is_finite().then_some(v))
                .collect(),
            dof: r.dof,
            estimated: r.n_estimated(),
            noise: r.noise_variance.is_finite().then_some(r.noise_variance),
            spline_error,
            user_function: user_function_id(&trial.function).map(|id| {
                UserFunctionEntry::from(&UserFunction {
                    id: id.into(),
                    name: id.into(),
                    formula: trial.formula.clone(),
                    params: trial
                        .parameters
                        .iter()
                        .map(|p| UserParam::new(&p.name, p.value))
                        .collect(),
                    description: String::new(),
                })
            }),
        }
    }
}

pub(crate) fn save_model(curve: &mut Workbook, trial: &FitTrial) {
    curve.metadata.push((
        MODEL_KEY.into(),
        serde_json::to_string(&ModelData::from_trial(trial)).expect("fit model serializes"),
    ));
}

pub(crate) fn fit_domain(x: &[f64]) -> [f64; 2] {
    x.iter()
        .copied()
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| {
            [lo.min(x), hi.max(x)]
        })
}

fn model_data(
    project: &Project,
    record: &OperationRecord,
    fit: &FitOptions,
    curve_x: &Column,
    dataset: usize,
) -> OpResult<ModelData> {
    if fit.mode == FitKind::Global {
        let report = record
            .output_sheets
            .first()
            .and_then(|&id| project.sheet(id))
            .ok_or("The fit report was deleted.")?;
        let params = report
            .columns
            .iter()
            .skip(1)
            .step_by(2)
            .take(fit.shared.len())
            .map(|c| c.to_f64_vec().get(dataset).copied().unwrap_or(f64::NAN))
            .collect();
        return Ok(ModelData {
            domain: fit_domain(&curve_x.to_f64_vec()),
            params,
            ..Default::default()
        });
    }
    if dataset != 0 || fit.mode != FitKind::Single {
        return Err("Choose a dataset of a one-dimensional fit.".into());
    }
    if !fit.evaluation_model.is_null() {
        return serde_json::from_value(fit.evaluation_model.clone())
            .map_err(|e| format!("The stored fit model is invalid: {e}."));
    }
    // Older single-curve records have coefficients but no covariance or fitted knot values.
    let (graph, plots) = fit.target(project, &record.inputs)?;
    let (layer, plot) = plots[0];
    let request = fit.request();
    if NonparametricKind::from_id(&fit.function).is_some() {
        let trial = fit_trial(project, graph, layer, plot, &request, &[], None)?;
        return Ok(ModelData::from_trial(&trial));
    }
    let scale = if fit.center_scale {
        let data = fit_data_of(project, graph, layer, plot, &request)?;
        request.x_scale(&data.x)?.map(|s| [s.mean, s.std])
    } else {
        None
    };
    Ok(ModelData {
        domain: fit_domain(&curve_x.to_f64_vec()),
        params: fit.fitted.clone(),
        scale,
        ..Default::default()
    })
}

enum Function {
    Parametric(ModeFunction),
    Piecewise(Interpolant, bool),
}

struct Evaluator<'a> {
    function: Function,
    data: &'a ModelData,
    scale: Option<XScale>,
    polynomial: bool,
}

impl<'a> Evaluator<'a> {
    fn new(project: &Project, id: &str, data: &'a ModelData) -> OpResult<Self> {
        let function = if let Some(kind) = NonparametricKind::from_id(id) {
            let [x, y] = data.knots.as_ref().ok_or("The fit has no stored knots.")?;
            let curve = Interpolant::new(x, y, kind.method()).map_err(|e| e.to_string())?;
            Function::Piecewise(curve, kind == NonparametricKind::InterpNearest)
        } else {
            let f = if let Some(user) = &data.user_function {
                let def = novaplot_analysis::fit::UserFunction::from(user.clone());
                let compiled = def.compile().map_err(|e| e.to_string())?;
                ModeFunction::User {
                    def: Box::new(def),
                    compiled: Box::new(compiled),
                    id: id.into(),
                }
            } else {
                mode_function(project, id)?
            };
            if f.names().len() != data.params.len() || data.params.iter().any(|v| !v.is_finite()) {
                return Err("The fit has no usable coefficients.".into());
            }
            Function::Parametric(f)
        };
        Ok(Self {
            function,
            data,
            scale: data.scale.map(|[mean, std]| XScale { mean, std }),
            polynomial: crate::fit_workbench::polynomial_degree(id).is_some(),
        })
    }

    fn model_x(&self, x: f64) -> f64 {
        self.scale.map_or(x, |s| s.at(x))
    }

    fn value(&self, x: f64) -> f64 {
        match &self.function {
            Function::Parametric(ModeFunction::Library(f)) => {
                f.eval(self.model_x(x), &self.data.params)
            }
            Function::Parametric(ModeFunction::User { compiled, .. }) => {
                compiled.eval(x, &self.data.params)
            }
            Function::Piecewise(f, _) => f.eval(x, Extrapolation::Method),
        }
    }

    fn derivative(&self, x: f64, order: usize) -> f64 {
        match &self.function {
            Function::Piecewise(f, _) => f.derivative(x, order),
            _ if self.polynomial => {
                let mut coefficients = self.data.params.clone();
                for _ in 0..order {
                    coefficients = poly_derivative(&coefficients);
                }
                polynomial(&coefficients, self.model_x(x))
                    / self.scale.map_or(1.0, |s| s.std.powi(order as i32))
            }
            _ => {
                let [lo, hi] = self.data.domain;
                let scale = ((hi - lo).abs() * 0.1).max(f64::MIN_POSITIVE);
                derivative(&|x| self.value(x), x, scale, order)
            }
        }
    }

    fn integral(&self, from: f64, to: f64) -> f64 {
        match &self.function {
            Function::Piecewise(f, nearest) => {
                let a = from.min(to);
                let b = from.max(to);
                let mut breaks = vec![a];
                breaks.extend(
                    piece_boundaries(f, *nearest)
                        .into_iter()
                        .filter(|x| a < *x && *x < b),
                );
                breaks.push(b);
                let sum: f64 = breaks
                    .windows(2)
                    .map(|pair| {
                        // Two interior Gauss nodes integrate a cubic exactly and avoid step jumps.
                        let (left, right) = (pair[0], pair[1]);
                        let mid = left.midpoint(right);
                        let half = (right - left) / 2.0;
                        let offset = half / 3.0_f64.sqrt();
                        half * (self.value(mid - offset) + self.value(mid + offset))
                    })
                    .sum();
                if from > to { -sum } else { sum }
            }
            _ if self.polynomial => {
                let mut antiderivative = vec![0.0];
                antiderivative.extend(
                    self.data
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, p)| p / (i + 1) as f64),
                );
                (polynomial(&antiderivative, self.model_x(to))
                    - polynomial(&antiderivative, self.model_x(from)))
                    * self.scale.map_or(1.0, |s| s.std)
            }
            _ => integral(&|x| self.value(x), from, to),
        }
    }

    fn inverse_breaks(&self) -> Vec<f64> {
        let [lo, hi] = self.data.domain;
        if self.polynomial {
            let mut breaks = vec![lo];
            breaks.extend(
                poly_roots(
                    &poly_derivative(&self.data.params),
                    self.model_x(lo),
                    self.model_x(hi),
                )
                .into_iter()
                .map(|x| self.scale.map_or(x, |s| s.mean + s.std * x)),
            );
            breaks.push(hi);
            return breaks;
        }
        if let Function::Piecewise(f, nearest) = &self.function {
            let boundaries = piece_boundaries(f, *nearest);
            let mut breaks = vec![lo];
            for pair in boundaries.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if !nearest {
                    let width = b - a;
                    // On a cubic piece the derivative is quadratic. Sample in its interior
                    // to avoid taking a derivative from the adjacent piece at a knot.
                    let [p, q, r] = [0.25, 0.5, 0.75].map(|t| f.derivative(a + width * t, 1));
                    let coef = [q, 2.0 * (r - p), 8.0 * ((r - q) + (p - q))];
                    breaks.extend(
                        poly_roots(&coef, -0.5, 0.5)
                            .into_iter()
                            .map(|t| a + width * (t + 0.5)),
                    );
                }
                breaks.push(b);
            }
            breaks.extend(boundaries.first().copied());
            breaks.push(hi);
            breaks.sort_by(f64::total_cmp);
            breaks.dedup();
            return breaks;
        }
        const STEPS: usize = 4096;
        let slope = |x| self.derivative(x, 1);
        let mut breaks = vec![lo];
        let (mut a, mut da) = (lo, slope(lo));
        for i in 1..=STEPS {
            let b = if i == STEPS {
                hi
            } else {
                lo + (hi - lo) * (i as f64 / STEPS as f64)
            };
            let db = slope(b);
            if da != 0.0
                && db != 0.0
                && da.is_sign_positive() != db.is_sign_positive()
                && let Some(x) = brent(&slope, a, b)
            {
                breaks.push(x);
            }
            breaks.push(b);
            (a, da) = (b, db);
        }
        breaks
    }

    fn inverse(&self, target: f64, breaks: &[f64]) -> Vec<[f64; 2]> {
        if let Function::Piecewise(_, true) = &self.function {
            let mut out: Vec<[f64; 2]> = Vec::new();
            for pair in breaks.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if self.value(a.midpoint(b)) == target {
                    let start = if self.value(a) == target {
                        a
                    } else {
                        a.next_up()
                    };
                    if let Some(last) = out.last_mut().filter(|v| v[1] == a) {
                        last[1] = b;
                    } else {
                        out.push([start, b]);
                    }
                }
            }
            if breaks.len() == 1 && self.value(breaks[0]) == target {
                out.push([breaks[0], breaks[0]]);
            }
            return out;
        }
        if self.polynomial {
            let mut p = self.data.params.clone();
            p[0] -= target;
            if p[1..].iter().all(|&x| x == 0.0) && p[0] == 0.0 {
                return vec![self.data.domain];
            }
            let [lo, hi] = self.data.domain.map(|x| self.model_x(x));
            return poly_roots(&p, lo, hi)
                .into_iter()
                .map(|x| {
                    let x = self.scale.map_or(x, |s| s.mean + s.std * x);
                    [x, x]
                })
                .collect();
        }
        roots(&|x| self.value(x) - target, breaks)
    }

    fn band(&self, fit: &FitOptions, x: &[f64]) -> Vec<f64> {
        if fit.band == FitBand::None {
            return Vec::new();
        }
        match &self.function {
            Function::Piecewise(..) => self.data.spline_error.map_or_else(Vec::new, |error| {
                vec![error * student_t_quantile(0.5 + fit.band_level / 2.0, f64::INFINITY); x.len()]
            }),
            Function::Parametric(f)
                if self.data.covariance.len() == self.data.params.len().pow(2) =>
            {
                let covariance: Vec<_> = self
                    .data
                    .covariance
                    .iter()
                    .map(|x| x.unwrap_or(f64::NAN))
                    .collect();
                let stats = BandFit {
                    params: &self.data.params,
                    covariance: &covariance,
                    dof: self.data.dof,
                    estimated: self.data.estimated,
                    noise_variance: self.data.noise.unwrap_or(f64::NAN),
                };
                let x = scale_x(x, self.scale);
                let (conf, pred) =
                    band_widths(&*f.model(&x), stats, fit.band_level, fit.band_simultaneous);
                if fit.band == FitBand::Confidence {
                    conf
                } else {
                    pred
                }
            }
            _ => Vec::new(),
        }
    }
}

fn piece_boundaries(curve: &Interpolant, nearest: bool) -> Vec<f64> {
    if nearest {
        curve
            .x()
            .windows(2)
            .map(|pair| pair[0].midpoint(pair[1]))
            .collect()
    } else {
        curve.x().to_vec()
    }
}

fn polynomial(p: &[f64], x: f64) -> f64 {
    p.iter().rev().fold(0.0, |acc, &c| acc * x + c)
}

fn poly_derivative(p: &[f64]) -> Vec<f64> {
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(i, c)| i as f64 * c)
        .collect()
}

fn poly_roots(p: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let Some(degree) = p.iter().rposition(|&x| x != 0.0) else {
        return Vec::new();
    };
    if degree == 0 {
        return Vec::new();
    }
    let mut breaks = vec![lo];
    breaks.extend(
        poly_roots(&poly_derivative(&p[..=degree]), lo, hi)
            .into_iter()
            .filter(|&x| lo < x && x < hi),
    );
    breaks.push(hi);
    let f = |x| polynomial(&p[..=degree], x);
    let near_zero = |x: f64| {
        let bound = p[..=degree]
            .iter()
            .rev()
            .fold(0.0, |acc, c| acc * x.abs() + c.abs());
        f(x).abs() <= 8.0 * f64::EPSILON * bound
    };
    let mut out = Vec::new();
    if near_zero(lo) {
        out.push(lo);
    }
    for pair in breaks.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if near_zero(b) {
            if a != b {
                out.push(b);
            }
        } else if !near_zero(a)
            && let Some(x) = brent(&f, a, b)
        {
            out.push(x);
        }
    }
    out
}

fn make_output(
    f: &Evaluator<'_>,
    fit: &FitOptions,
    options: &EvaluationOptions,
    points: &[f64],
    [xu, yu]: [&str; 2],
) -> OpResult<Output> {
    use EvaluationKind as K;
    let mut sheet = crate::empty_workbook("FitEvaluation");
    sheet.columns.clear();
    let mut add = |name, role, unit: &str, values| {
        let mut c = column(sheet.columns.len(), name, role, Column::from_f64(values));
        c.meta.units = unit.into();
        sheet.columns.push(c);
    };
    let mut warnings = Vec::new();
    if options.kind == K::Inverse {
        let breaks = f.inverse_breaks();
        let (mut ys, mut starts, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for &y in points {
            let matches = f.inverse(y, &breaks);
            if matches.is_empty() {
                ys.push(y);
                starts.push(f64::NAN);
                ends.push(f64::NAN);
            }
            for [start, end] in matches {
                ys.push(y);
                starts.push(start);
                ends.push(if start == end { f64::NAN } else { end });
            }
        }
        add("Target Y", ColumnRole::X, yu, ys);
        add("Root X", ColumnRole::Y, xu, starts);
        add("Root interval end", ColumnRole::Ignore, xu, ends);
    } else if options.kind == K::Between {
        if points.len() < 2 {
            return Err("Integration between X values needs at least two values.".into());
        }
        add(
            "From X",
            ColumnRole::X,
            xu,
            points[..points.len() - 1].to_vec(),
        );
        add("To X", ColumnRole::Ignore, xu, points[1..].to_vec());
        add(
            "Integral",
            ColumnRole::Y,
            &ParamUnit::YTimesX.of(xu, yu),
            points
                .windows(2)
                .map(|pair| f.integral(pair[0], pair[1]))
                .collect(),
        );
    } else {
        add("X", ColumnRole::X, xu, points.to_vec());
        let (name, unit, values) = match options.kind {
            K::Value => (
                "Fit value",
                yu.to_owned(),
                points.iter().map(|&x| f.value(x)).collect::<Vec<_>>(),
            ),
            K::FirstDerivative => (
                "First derivative",
                ParamUnit::YPerX(1).of(xu, yu),
                points.iter().map(|&x| f.derivative(x, 1)).collect(),
            ),
            K::SecondDerivative => (
                "Second derivative",
                ParamUnit::YPerX(2).of(xu, yu),
                points.iter().map(|&x| f.derivative(x, 2)).collect(),
            ),
            K::Integral => {
                if !options.from.is_finite() {
                    return Err("The lower integration bound must be finite.".into());
                }
                (
                    "Integral",
                    ParamUnit::YTimesX.of(xu, yu),
                    points
                        .iter()
                        .map(|&x| f.integral(options.from, x))
                        .collect(),
                )
            }
            K::Between | K::Inverse => unreachable!(),
        };
        if options.band && options.kind == K::Value {
            let widths = f.band(fit, points);
            let limit = |sign| {
                values
                    .iter()
                    .zip(&widths)
                    .map(|(v, w)| v + sign * w)
                    .collect()
            };
            let (lo, hi) = if widths.is_empty() {
                warnings.push("This fit has no band available.".into());
                (vec![f64::NAN; values.len()], vec![f64::NAN; values.len()])
            } else {
                (limit(-1.0), limit(1.0))
            };
            add(name, ColumnRole::Y, &unit, values);
            add("Band lower", ColumnRole::Y, yu, lo);
            add("Band upper", ColumnRole::Y, yu, hi);
        } else {
            add(name, ColumnRole::Y, &unit, values);
        }
    }
    Ok(Output {
        sheets: vec![sheet],
        message: format!("Evaluated {}.", fit.function),
        warnings,
        ..Default::default()
    })
}
