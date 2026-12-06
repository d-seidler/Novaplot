//! Settings and results for comparing and diagnosing single-curve fits.

use novaplot_analysis::fit::diagnostics::ResidualDiagnostics;
use serde::{Deserialize, Serialize};

use crate::fit_workbench::{FitTarget, FitWorkbench};
use crate::fitting::{fit_data_of, scale_x};
use crate::jobs::{JobId, JobKind, Progress};
use crate::{FitData, FitRequest, FitTrial, OpResult, Project, Session};

/// One comparison setting for a fit row and its operation record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FitComparison {
    /// Optional user-assigned row name.
    pub name: String,
    /// Active and inactive point exclusion conditions.
    pub rules: Vec<ExclusionRule>,
    /// Held-out data on which to score the fitted model.
    pub validation: ValidationSource,
}

novaplot_core::inspectable!(FitComparison, "Fit comparison", "Name and rules for a single fit.", {
    essentials ["name"]
    props {
        name: "Fit name", "The name of a fit row in the workbench and kept report.", section = Appearance;
    }
    children {}
    lists { rules => "rule" }
});

/// A point exclusion condition. Enabled rules are combined by union.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExclusionRule {
    /// Whether this rule participates in fitting.
    pub enabled: bool,
    /// Quantity and comparison to apply.
    pub kind: ExclusionKind,
    /// X or Y cutoff, or a positive multiple of residual σ.
    pub threshold: f64,
}

impl ExclusionRule {
    /// Whether an enabled rule excludes this X/Y pair.
    pub fn excludes_xy(self, x: f64, y: f64) -> bool {
        self.enabled
            && match self.kind {
                ExclusionKind::XBelow => x < self.threshold,
                ExclusionKind::XAbove => x > self.threshold,
                ExclusionKind::YBelow => y < self.threshold,
                ExclusionKind::YAbove => y > self.threshold,
                ExclusionKind::Residual => false,
            }
    }

    /// Whether a rule is enabled and uses the preliminary fit's residuals.
    pub fn uses_residuals(self) -> bool {
        self.enabled && self.kind == ExclusionKind::Residual
    }
}

/// Comparisons available for exclusion rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionKind {
    /// X below the threshold.
    XBelow,
    /// X above the threshold.
    XAbove,
    /// Y below the threshold.
    YBelow,
    /// Y above the threshold.
    YAbove,
    /// Absolute residual greater than a multiple of the preliminary fit's residual σ.
    Residual,
}

novaplot_core::choice_enum!(ExclusionKind {
    XBelow => ("x_below", "x < a"),
    XAbove => ("x_above", "x > b"),
    YBelow => ("y_below", "y < a"),
    YAbove => ("y_above", "y > b"),
    Residual => ("residual", "|residual| > k·σ"),
});

novaplot_core::inspectable!(ExclusionRule, "Exclusion rule", "An optional test that leaves points out of a curve fit.", {
    essentials ["enabled", "kind", "threshold"]
    props {
        enabled: "Use", "Apply this rule when fitting the curve.", section = Appearance;
        kind: "Comparison", "The X, Y or residual condition.", section = Appearance;
        threshold: "Threshold", "The cutoff in X or Y units, or a positive multiple of residual σ from the preliminary fit.", section = Appearance;
    }
    children {}
    lists {}
});

/// Data scored using the parameters fitted to the training points.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ValidationSource {
    /// Do not score validation data.
    #[default]
    None,
    /// Score points held out by click exclusions and rules.
    Excluded,
    /// Score the finite X/Y points of a second curve.
    Plot {
        /// Identity of the second curve.
        #[serde(flatten)]
        target: FitTarget,
    },
}

impl ValidationSource {
    pub(crate) fn documents(self, session: &Session) -> OpResult<Vec<novaplot_core::DocId>> {
        let Self::Plot { target } = self else {
            return Ok(Vec::new());
        };
        let graph = session
            .project
            .graph_pos(target.graph)
            .ok_or("The validation graph no longer exists.")?;
        session.fit_documents(graph, &[(target.layer, target.plot)])
    }
}

/// Unweighted error on the validation dataset.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ValidationScore {
    /// Number of validation points scored.
    pub points: usize,
    /// Sum of squared prediction errors.
    pub sse: f64,
    /// Root mean squared prediction error, with the validation sample size as divisor.
    pub rmse: f64,
}

/// A strongly correlated coefficient pair.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CorrelationWarning {
    /// First parameter name.
    pub first: String,
    /// Second parameter name.
    pub second: String,
    /// Correlation coefficient.
    pub rho: f64,
}

impl CorrelationWarning {
    /// Message and possible remedies for this pair.
    pub fn message(&self) -> String {
        format!(
            "{} and {} are strongly correlated. Fix one or widen the X range.",
            self.first, self.second
        )
    }
}

impl FitTrial {
    /// Evaluate this row's fitted model on arbitrary X values.
    pub fn evaluate(&self, project: &Project, x: &[f64]) -> OpResult<Vec<f64>> {
        if let Some(f) = &self.nonparametric {
            return Ok(f.eval(x));
        }
        let f = crate::fit_modes::mode_function(project, &self.function)?;
        let x = scale_x(x, self.x_scale);
        let mut y = vec![0.0; x.len()];
        f.model(&x).eval(&self.result.params, &mut y);
        Ok(y)
    }

    /// Parameter pairs with absolute correlation greater than 0.95.
    pub fn correlation_warnings(&self) -> Vec<CorrelationWarning> {
        let p = self.parameters.len();
        let mut result = Vec::new();
        for i in 0..p {
            for j in i + 1..p {
                if let Some(&rho) = self.result.correlation.get(i * p + j)
                    && rho.abs() > 0.95
                {
                    result.push(CorrelationWarning {
                        first: self.parameters[i].name.clone(),
                        second: self.parameters[j].name.clone(),
                        rho,
                    });
                }
            }
        }
        result
    }

    /// Source indices of fitted points above either outlier threshold.
    pub fn suggested_outliers(&self, k: f64) -> impl Iterator<Item = usize> + '_ {
        let limit = 2.0 * self.result.n_estimated() as f64 / self.result.n_used as f64;
        self.point_indices
            .iter()
            .copied()
            .zip(self.result.studentised.iter().zip(&self.result.leverage))
            .filter_map(move |(point, (&r, &h))| (r.abs() > k || h > limit).then_some(point))
    }

    /// Whether this fitted source point should be marked as a suggested outlier.
    pub fn suggests_outlier(&self, point: usize, k: f64) -> bool {
        self.point_indices
            .binary_search(&point)
            .ok()
            .is_some_and(|i| {
                let limit = 2.0 * self.result.n_estimated() as f64 / self.result.n_used as f64;
                self.result.studentised.get(i).is_some_and(|r| r.abs() > k)
                    || self.result.leverage.get(i).is_some_and(|h| *h > limit)
            })
    }
}

impl FitComparison {
    pub(crate) fn validate(&self) -> OpResult<()> {
        if self.rules.iter().any(|r| {
            !r.threshold.is_finite() || (r.kind == ExclusionKind::Residual && r.threshold <= 0.0)
        }) {
            return Err(
                "Exclusion thresholds must be finite and residual multipliers must be positive."
                    .into(),
            );
        }
        Ok(())
    }
}

pub(crate) fn validation_score(
    project: &Project,
    graph: usize,
    layer: usize,
    plot: usize,
    trial: &FitTrial,
) -> OpResult<Option<ValidationScore>> {
    let data = match trial.request.comparison.validation {
        ValidationSource::None => return Ok(None),
        ValidationSource::Excluded => {
            let all = fit_data_of(project, graph, layer, plot, &FitRequest::default())?;
            let mut selected = FitData::default();
            for ((i, x), y) in all.indices.into_iter().zip(all.x).zip(all.y) {
                if trial.excluded_points.binary_search(&i).is_ok() {
                    selected.x.push(x);
                    selected.y.push(y);
                }
            }
            selected
        }
        ValidationSource::Plot { target } => {
            let g = project
                .graph_pos(target.graph)
                .ok_or("The validation graph no longer exists.")?;
            if (g, target.layer, target.plot) == (graph, layer, plot) {
                return Err("Choose a different plot for validation.".into());
            }
            fit_data_of(
                project,
                g,
                target.layer,
                target.plot,
                &FitRequest::default(),
            )?
        }
    };
    if data.x.is_empty() {
        return Ok(None);
    }
    let y = trial.evaluate(project, &data.x)?;
    let sse = data
        .y
        .iter()
        .zip(y)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>();
    let points = data.x.len();
    Ok(sse.is_finite().then(|| ValidationScore {
        points,
        sse,
        rmse: (sse / points as f64).sqrt(),
    }))
}

impl FitWorkbench {
    /// Index-checked access to one single-curve fit row.
    pub fn comparison_row(&self, row: usize) -> OpResult<&FitTrial> {
        self.rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))
    }
}

impl Session {
    /// Renames a row. Its name is kept in the fit record when the row is kept.
    pub fn workbench_rename(&mut self, row: usize, name: String) -> OpResult<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a name for the fit.".into());
        }
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        let t = w
            .rows
            .get_mut(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        t.request.comparison.name = name.to_owned();
        if w.current == Some(row) && w.record.is_some() {
            w.request.comparison.name = name.to_owned();
        }
        Ok(())
    }

    /// Builds a new request from a row for a robust fit or for suggesting exclusions.
    fn workbench_outlier_request(&self, row: usize, robust: bool) -> OpResult<FitRequest> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let t = w.comparison_row(row)?;
        let mut request = t.request.clone();
        request.comparison.name.clear();
        if robust {
            if t.nonparametric.is_some() {
                return Err("Robust fitting requires a parametric model.".into());
            }
            request.robust = novaplot_analysis::fit::RobustMode::Bisquare;
        } else {
            let suggested: Vec<_> = t
                .suggested_outliers(self.prefs.get().fit_outlier_threshold)
                .collect();
            if suggested.is_empty() {
                return Err("The fit has no suggested outliers.".into());
            }
            request.excluded.extend(suggested);
            request.excluded.sort_unstable();
            request.excluded.dedup();
        }
        Ok(request)
    }

    /// Appends a fit with suggested outliers excluded or with Bisquare weighting.
    pub fn workbench_outlier_variant(&mut self, row: usize, robust: bool) -> OpResult<usize> {
        let request = self.workbench_outlier_request(row, robust)?;
        self.workbench_try_requested(request)
    }

    /// Queues a fit with suggested outliers excluded or with Bisquare weighting.
    pub fn workbench_outlier_variant_in_background(
        &mut self,
        row: usize,
        robust: bool,
    ) -> OpResult<JobId> {
        let request = self.workbench_outlier_request(row, robust)?;
        self.workbench_try_request_in_background(request)
    }

    /// Starts a cancellable contour preview for two fitted parameters of one row.
    pub fn workbench_start_contour(&mut self, row: usize, axes: [usize; 2]) -> OpResult<JobId> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let trial = w.comparison_row(row)?;
        let [a, b] = axes;
        if a == b
            || ![a, b].into_iter().all(|i| trial.contour_parameter(i))
            || trial.result.dof == 0
        {
            return Err(
                "Choose two distinct estimated parameters with positive standard errors.".into(),
            );
        }
        let trial = trial.clone();
        let edit_id = w.edit_id();
        let target = w.target;
        let g = self
            .project
            .graph_pos(target.graph)
            .ok_or("The fit graph no longer exists.")?;
        let docs = self.fit_documents(g, &[(target.layer, target.plot)])?;
        self.workbench_cancel_contour();
        let id = self.spawn_job(
            "Fit error contour",
            JobKind::Preview("fit_contour".into()),
            &docs,
            move |project, progress| {
                let contour = FitContour::compute(project, &trial, row, axes, progress)?;
                Ok(Box::new(move |s| {
                    let w = s
                        .fit_workbench
                        .as_mut()
                        .filter(|w| w.edit_id() == edit_id)
                        .ok_or("The fit workbench was closed.")?;
                    w.contour_job = None;
                    w.contour = Some(contour);
                    Ok("Fit error contour calculated.".into())
                }))
            },
        );
        let w = self.fit_workbench.as_mut().expect("checked");
        w.contour_job = Some(id);
        w.contour = None;
        Ok(id)
    }

    /// Cancels the current contour job.
    pub fn workbench_cancel_contour(&mut self) {
        if let Some(id) = self
            .fit_workbench
            .as_mut()
            .and_then(|w| w.contour_job.take())
        {
            self.jobs.cancel(id);
        }
    }
}

/// An error surface through the fit optimum, with other parameters held fixed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitContour {
    /// Row used for this error surface.
    pub row: usize,
    /// Chosen coefficient indices, in X/Y order.
    pub axes: [usize; 2],
    /// Coefficient names, in X/Y order.
    pub names: [String; 2],
    /// Grid X coordinates.
    pub x: Vec<f64>,
    /// Grid Y coordinates.
    pub y: Vec<f64>,
    /// Objective values in row-major order. Missing values serialize as null.
    pub values: Vec<f64>,
    /// Whether the objective is weighted.
    pub weighted: bool,
    /// Objective thresholds for the 68 and 95 percent contour lines.
    pub levels: [f64; 2],
    /// Polylines at each of the two confidence levels.
    pub lines: [Vec<Vec<(f64, f64)>>; 2],
}

impl FitTrial {
    /// Whether the coefficient can be used as a contour axis.
    pub fn contour_parameter(&self, i: usize) -> bool {
        self.result
            .std_errors
            .get(i)
            .is_some_and(|s| *s > 0.0 && s.is_finite())
            && self.result.dependent.get(i) == Some(&false)
    }
}

impl FitContour {
    fn compute(
        project: &Project,
        trial: &FitTrial,
        row: usize,
        axes: [usize; 2],
        progress: &Progress,
    ) -> OpResult<Self> {
        use novaplot_analysis::stats::Distribution;
        const SIDE: usize = 41;
        let r = &trial.result;
        let [a, b] = axes;
        let [x, y] = axes.map(|j| {
            (0..SIDE)
                .map(|i| r.params[j] + (6.0 * i as f64 / (SIDE - 1) as f64 - 3.0) * r.std_errors[j])
                .collect::<Vec<_>>()
        });
        if [&x, &y]
            .into_iter()
            .any(|axis| !axis.iter().all(|v| v.is_finite()) || axis[0] == axis[SIDE - 1])
        {
            return Err(
                "The parameter ranges are too small or too large to draw the contour.".into(),
            );
        }
        let f = crate::fit_modes::mode_function(project, &trial.function)?;
        let model_x = scale_x(&trial.data.x, trial.x_scale);
        let model = f.model(&model_x);
        let mut predicted = vec![0.0; trial.points];
        let is_robust = !r.robust_weights.is_empty();
        let weighted = trial.data.sigma.is_some() || is_robust;
        let weights: Vec<_> = (0..trial.points)
            .map(|i| {
                let w = trial
                    .data
                    .sigma
                    .as_ref()
                    .map_or(1.0, |s| (1.0 / s[i]).powi(2));
                w * r.robust_weights.get(i).copied().unwrap_or(1.0)
            })
            .collect();
        let mut objective = |params: &[f64]| {
            model.eval(params, &mut predicted);
            trial
                .data
                .y
                .iter()
                .zip(&predicted)
                .zip(&weights)
                .filter(|&(_, w)| *w > 0.0)
                .map(|((&data, &fit), w)| w * (data - fit).powi(2))
                .sum::<f64>()
        };
        let center = objective(&r.params);
        let scale = if is_robust && center > 0.0 {
            r.chi2 / center
        } else {
            1.0
        };
        let center = center * scale;
        let dof = r.dof as f64;
        let levels = [0.68, 0.95].map(|p: f64| {
            // Known observation variance: chi-square with two degrees of freedom.
            // Otherwise: two-parameter extra sum-of-squares F threshold.
            center
                + if trial.data.sigma.is_some() {
                    -2.0 * (-p).ln_1p()
                } else {
                    2.0 * (center / dof) * Distribution::F { dfn: 2.0, dfd: dof }.quantile(p)
                }
        });
        let mut values = Vec::with_capacity(SIDE * SIDE);
        let mut params = r.params.clone();
        let specs = trial
            .request
            .params
            .clone()
            .unwrap_or_else(|| f.default_specs(&model_x, &trial.data.y));
        let feasible = |i: usize, v: f64| {
            specs[i].lower.is_none_or(|lo| v >= lo) && specs[i].upper.is_none_or(|hi| v <= hi)
        };
        for (j, &py) in y.iter().enumerate() {
            params[b] = py;
            for &px in &x {
                progress.check()?;
                params[a] = px;
                values.push(if feasible(a, px) && feasible(b, py) {
                    objective(&params) * scale
                } else {
                    f64::NAN
                });
            }
            progress.set((j + 1) as f32 / SIDE as f32);
        }
        let lines =
            levels.map(|level| novaplot_plot::scene::grid_contour_lines(&x, &y, &values, level));
        Ok(Self {
            row,
            axes,
            names: axes.map(|i| trial.parameters[i].name.clone()),
            x,
            y,
            values,
            weighted,
            levels,
            lines,
        })
    }
}

/// Residual tests on the observations used as training data, in source order.
pub(crate) fn diagnostics(trial: &FitTrial) -> ResidualDiagnostics {
    novaplot_analysis::fit::diagnostics::residual_diagnostics(&trial.result.residuals)
}
