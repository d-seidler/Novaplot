//! Fit results where they are needed (QOL-02, QOL-05): the table of fits of the workbench
//! (sorting, ΔAIC, rows shown in the curve panel, duplicating a row's request) and the
//! results of a kept fit, found from its fitted curve: copied as text, TSV or LaTeX, written
//! into a result box on the graph, the model fitted to every plot of the layer (one summary
//! sheet) and the fit opened again in the workbench.
//!
//! A kept fit is read back from its report sheet (`FitNL1`), the sheet next to the curve
//! sheet (`FitNLCurve1`) the fitted curve plots; parameter units are derived from the units of
//! the data's X and Y columns by the model's definition (see [`parameter_unit`]).

use std::cmp::Ordering;

use novaplot_analysis::library::by_id;
use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnRole};
use novaplot_plot::TextLabel;

use crate::fit_workbench::FitWorkbench;
use crate::fitting::{
    FitParameter, FitRequest, FitTrial, FitWeighting, GRAPH_ID_KEY, column, fmt, is_fit_sheet,
};
use crate::project::{Workbook, sheet_address};
use crate::{OpResult, Session};

/// A sortable column of the table of fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitColumn {
    /// Editable fit name.
    Name,
    /// The function id.
    Function,
    /// Number of parameters.
    Params,
    /// R².
    RSquared,
    /// Reduced χ².
    ReducedChi2,
    /// Akaike information criterion.
    Aic,
    /// Bayesian information criterion.
    Bic,
    /// AIC minus the smallest AIC of the table.
    DeltaAic,
    /// Sum of squared errors.
    Sse,
    /// Adjusted R².
    AdjustedRSquared,
    /// Residual root mean square.
    Rmse,
    /// Error degrees of freedom.
    Dfe,
    /// Relative Akaike weight in [0, 1].
    AkaikeWeight,
    /// Validation sum of squared errors.
    ValidationSse,
    /// Validation root mean square error.
    ValidationRmse,
    /// Residual reweighting mode.
    Robust,
}

impl FitColumn {
    /// All columns in table order.
    pub const ALL: [FitColumn; 16] = [
        FitColumn::Name,
        FitColumn::Function,
        FitColumn::Params,
        FitColumn::RSquared,
        FitColumn::ReducedChi2,
        FitColumn::Aic,
        FitColumn::Bic,
        FitColumn::DeltaAic,
        FitColumn::Sse,
        FitColumn::AdjustedRSquared,
        FitColumn::Rmse,
        FitColumn::Dfe,
        FitColumn::AkaikeWeight,
        FitColumn::ValidationSse,
        FitColumn::ValidationRmse,
        FitColumn::Robust,
    ];

    /// Header text.
    pub fn label(self) -> &'static str {
        match self {
            FitColumn::Name => "Name",
            FitColumn::Function => "Function",
            FitColumn::Params => "Params",
            FitColumn::RSquared => "R²",
            FitColumn::ReducedChi2 => "Reduced χ²",
            FitColumn::Aic => "AIC",
            FitColumn::Bic => "BIC",
            FitColumn::DeltaAic => "ΔAIC",
            FitColumn::Sse => "SSE",
            FitColumn::AdjustedRSquared => "Adj. R²",
            FitColumn::Rmse => "RMSE",
            FitColumn::Dfe => "DFE",
            FitColumn::AkaikeWeight => "Akaike weight",
            FitColumn::ValidationSse => "Validation SSE",
            FitColumn::ValidationRmse => "Validation RMSE",
            FitColumn::Robust => "Robust",
        }
    }

    /// What the column means (header tooltip).
    pub fn help(self) -> &'static str {
        match self {
            FitColumn::Name => "The fit name. Double-click a name to edit it.",
            FitColumn::Function => "The fitted function.",
            FitColumn::Params => "Number of parameters of the function (fixed ones included).",
            FitColumn::RSquared => "Coefficient of determination: 1 is a perfect fit.",
            FitColumn::ReducedChi2 => {
                "χ² per degree of freedom: about 1 when the errors are the weights."
            }
            FitColumn::Aic => {
                "Akaike information criterion: smaller is better; it penalises extra parameters."
            }
            FitColumn::Bic => {
                "Bayesian information criterion: smaller is better; penalises parameters more than AIC."
            }
            FitColumn::DeltaAic => {
                "AIC minus the best AIC: below 2 the models are about equally good, above 10 the worse one has no support."
            }
            FitColumn::Sse => "Sum of squared residuals in the original Y units squared.",
            FitColumn::AdjustedRSquared => "R² adjusted for the estimated parameter count.",
            FitColumn::Rmse => "Root mean square error in the original Y units.",
            FitColumn::Dfe => {
                "Error degrees of freedom. For a smoothing spline, point count minus effective model degrees of freedom."
            }
            FitColumn::AkaikeWeight => {
                "Relative Akaike weight across all parametric rows. Compare fits using the same data and weighting."
            }
            FitColumn::ValidationSse => "Sum of squared prediction errors on held-out data.",
            FitColumn::ValidationRmse => "Root mean squared prediction error per held-out point.",
            FitColumn::Robust => "Whether the row used residual reweighting.",
        }
    }
}

impl FitWorkbench {
    /// AIC differences and model weights for the table in fit order.
    pub fn akaike(&self) -> Vec<(f64, f64)> {
        let aic: Vec<_> = self
            .rows
            .iter()
            .map(|t| {
                if t.nonparametric.is_some() {
                    f64::NAN
                } else {
                    t.result.aic
                }
            })
            .collect();
        novaplot_analysis::fit::diagnostics::akaike_weights(&aic)
    }

    /// AIC of row `row` minus the smallest AIC of the table.
    pub fn delta_aic(&self, row: usize) -> f64 {
        self.akaike().get(row).map_or(f64::NAN, |&(d, _)| d)
    }

    /// Numeric table cell. Unavailable values and text columns return NaN.
    pub fn comparison_value(&self, row: usize, col: FitColumn, akaike: (f64, f64)) -> f64 {
        let t = &self.rows[row];
        let r = &t.result;
        if t.nonparametric.is_some()
            && matches!(
                col,
                FitColumn::Params
                    | FitColumn::Aic
                    | FitColumn::Bic
                    | FitColumn::DeltaAic
                    | FitColumn::AkaikeWeight
                    | FitColumn::AdjustedRSquared
                    | FitColumn::ReducedChi2
            )
        {
            return f64::NAN;
        }
        match col {
            FitColumn::Name | FitColumn::Function | FitColumn::Robust => f64::NAN,
            FitColumn::Params => t.parameters.len() as f64,
            FitColumn::RSquared => r.r_squared,
            FitColumn::ReducedChi2 => r.reduced_chi2,
            FitColumn::Aic => r.aic,
            FitColumn::DeltaAic => akaike.0,
            FitColumn::Bic => r.bic,
            FitColumn::Sse => r.rss,
            FitColumn::AdjustedRSquared => {
                if r.dof > 0 {
                    r.adj_r_squared
                } else {
                    f64::NAN
                }
            }
            FitColumn::Rmse => {
                if t.nonparametric.is_some() {
                    t.rmse
                } else {
                    (r.rss / r.dof as f64).sqrt()
                }
            }
            FitColumn::Dfe => {
                if let Some(f) = &t.nonparametric {
                    f.effective_dof.map_or(f64::NAN, |d| t.points as f64 - d)
                } else {
                    r.dof as f64
                }
            }
            FitColumn::AkaikeWeight => akaike.1,
            FitColumn::ValidationSse => t.validation.map_or(f64::NAN, |v| v.sse),
            FitColumn::ValidationRmse => t.validation.map_or(f64::NAN, |v| v.rmse),
        }
    }

    /// The rows in the order of column `col` (ascending, or descending with `descending`);
    /// equal values keep the order in which they were fitted, values that are not numbers
    /// come last.
    pub fn sorted_rows(&self, col: FitColumn, descending: bool) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..self.rows.len()).collect();
        let akaike = self.akaike();
        rows.sort_by(|&a, &b| {
            let ord = if matches!(
                col,
                FitColumn::Function | FitColumn::Name | FitColumn::Robust
            ) {
                let text = |i: usize| match col {
                    FitColumn::Name => self.rows[i].request.comparison.name.as_str(),
                    FitColumn::Robust => self.rows[i].request.robust.label(),
                    _ => self.rows[i].function.as_str(),
                };
                text(a).to_lowercase().cmp(&text(b).to_lowercase())
            } else {
                let (x, y) = (
                    self.comparison_value(a, col, akaike[a]),
                    self.comparison_value(b, col, akaike[b]),
                );
                match (x.is_nan(), y.is_nan()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => return Ordering::Greater,
                    (false, true) => return Ordering::Less,
                    _ => x.total_cmp(&y),
                }
            };
            if descending { ord.reverse() } else { ord }
        });
        rows
    }
}

const FIT_COLUMNS_OPTION: &str = "fit_workbench.columns";

impl Session {
    /// Visible table columns in display order. The name is always available for row selection.
    pub fn workbench_columns(&self) -> Vec<FitColumn> {
        self.prefs.get().fit_columns()
    }

    /// Remembers visible comparison columns.
    pub fn workbench_set_columns(&mut self, columns: &[FitColumn]) {
        let visible: Vec<_> = FitColumn::ALL
            .into_iter()
            .filter(|col| *col == FitColumn::Name || columns.contains(col))
            .collect();
        self.prefs
            .set_last_options(FIT_COLUMNS_OPTION, serde_json::json!(visible));
    }
}

impl crate::prefs::Preferences {
    /// Visible columns remembered for the table of fits.
    pub fn fit_columns(&self) -> Vec<FitColumn> {
        self.last_options
            .get(FIT_COLUMNS_OPTION)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_else(|| FitColumn::ALL.to_vec())
    }
}

/// How fit parameters are copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamFormat {
    /// Readable lines: `xc = 1.5 ± 0.02 s`.
    Text,
    /// Tab-separated rows for a spreadsheet: parameter, value, error, unit.
    Tsv,
    /// A LaTeX `tabular` with value ± error and the units.
    Latex,
}

impl ParamFormat {
    /// Name for messages.
    pub fn label(self) -> &'static str {
        match self {
            ParamFormat::Text => "text",
            ParamFormat::Tsv => "TSV",
            ParamFormat::Latex => "LaTeX",
        }
    }
}

/// The results of a fit as they are copied, written into a result box or a summary sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct FitSummary {
    /// Function id (`Gauss`, `user:<id>`).
    pub function: String,
    /// Formula without `y =`.
    pub formula: String,
    /// Parameters with errors.
    pub parameters: Vec<FitParameter>,
    /// Unit of each parameter (empty: none or not known).
    pub units: Vec<String>,
    /// R².
    pub r_squared: f64,
    /// Reduced χ².
    pub reduced_chi2: f64,
    /// AIC.
    pub aic: f64,
    /// BIC.
    pub bic: f64,
    /// Number of points fitted.
    pub points: usize,
    /// Statistics used in place of the parameter table for a nonparametric fit.
    pub nonparametric: Option<Vec<(&'static str, f64)>>,
}

/// `v ± e` with the unit, or `v (fixed)` for a parameter held at its start value.
fn value_text(p: &FitParameter, unit: &str) -> String {
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    if p.fixed {
        format!("{}{unit} (fixed)", fmt(p.value))
    } else {
        format!("{} ± {}{unit}", fmt(p.value), fmt(p.std_error))
    }
}

/// A number for LaTeX math: `1.5e-5` becomes `1.5\times10^{-5}`.
fn latex_number(v: f64) -> String {
    let s = fmt(v);
    match s.split_once('e') {
        Some((m, e)) => format!("{m}\\times10^{{{}}}", e.trim_start_matches('+')),
        None if v.is_nan() => "\\mathrm{NaN}".into(),
        None => s,
    }
}

/// Text for a LaTeX text cell (special characters escaped).
fn latex_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '%' | '&' | '_' | '#' | '$' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            'µ' | 'μ' => out.push_str("\\textmu{}"),
            '°' => out.push_str("\\textdegree{}"),
            _ => out.push(c),
        }
    }
    out
}

/// A parameter name as LaTeX math: `y0` → `y_{0}`, `tau` → `\tau`.
fn latex_name(name: &str) -> String {
    const GREEK: [&str; 12] = [
        "alpha", "beta", "gamma", "delta", "epsilon", "theta", "kappa", "lambda", "mu", "nu",
        "sigma", "tau",
    ];
    if GREEK.contains(&name) {
        return format!("\\{name}");
    }
    let clean: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut chars = clean.chars();
    match chars.next() {
        Some(c) if clean.len() > 1 => format!("{c}_{{{}}}", chars.as_str()),
        _ => clean,
    }
}

impl FitSummary {
    /// The summary of a fit tried in the workbench, with the units of the data's columns.
    pub fn of_trial(t: &FitTrial, x_unit: &str, y_unit: &str) -> Self {
        let x_unit = if t.request.center_scale { "" } else { x_unit };
        Self {
            function: t.function.clone(),
            formula: t.formula.clone(),
            units: t
                .parameters
                .iter()
                .map(|p| parameter_unit(&t.function, &p.name, x_unit, y_unit))
                .collect(),
            parameters: t.parameters.clone(),
            r_squared: t.result.r_squared,
            reduced_chi2: t.result.reduced_chi2,
            aic: t.result.aic,
            bic: t.result.bic,
            points: t.points,
            nonparametric: t
                .nonparametric
                .as_ref()
                .map(|_| crate::fit_workbench::statistics(t)),
        }
    }

    fn unit(&self, i: usize) -> &str {
        self.units.get(i).map_or("", String::as_str)
    }

    /// The parameters (and goodness of fit) in `format`.
    pub fn to_text(&self, format: ParamFormat) -> String {
        if let Some(stats) = &self.nonparametric {
            return self.nonparametric_text(stats, format);
        }
        let mut out = String::new();
        match format {
            ParamFormat::Text => {
                out.push_str(&format!("{}: y = {}\n", self.function, self.formula));
                for (i, p) in self.parameters.iter().enumerate() {
                    out.push_str(&format!("{} = {}\n", p.name, value_text(p, self.unit(i))));
                }
                out.push_str(&format!(
                    "R² = {}, reduced χ² = {}, N = {}\n",
                    fmt(self.r_squared),
                    fmt(self.reduced_chi2),
                    self.points
                ));
            }
            ParamFormat::Tsv => {
                out.push_str("Parameter\tValue\tStandard Error\tUnit\n");
                for (i, p) in self.parameters.iter().enumerate() {
                    out.push_str(&format!(
                        "{}\t{}\t{}\t{}\n",
                        p.name,
                        fmt(p.value),
                        fmt(p.std_error),
                        self.unit(i)
                    ));
                }
                for (name, v) in [
                    ("R²", self.r_squared),
                    ("Reduced χ²", self.reduced_chi2),
                    ("AIC", self.aic),
                    ("BIC", self.bic),
                    ("N", self.points as f64),
                ] {
                    out.push_str(&format!("{name}\t{}\t\t\n", fmt(v)));
                }
            }
            ParamFormat::Latex => {
                out.push_str(&format!(
                    "% {}: y = {}\n",
                    self.function,
                    self.formula.replace('\n', " ")
                ));
                out.push_str(
                    "\\begin{tabular}{lll}\n\\hline\nParameter & Value & Unit \\\\\n\\hline\n",
                );
                for (i, p) in self.parameters.iter().enumerate() {
                    let value = if p.fixed {
                        format!("${}$ (fixed)", latex_number(p.value))
                    } else {
                        format!(
                            "${} \\pm {}$",
                            latex_number(p.value),
                            latex_number(p.std_error)
                        )
                    };
                    out.push_str(&format!(
                        "${}$ & {value} & {} \\\\\n",
                        latex_name(&p.name),
                        latex_text(self.unit(i))
                    ));
                }
                out.push_str(&format!(
                    "\\hline\n$R^2$ & ${}$ & \\\\\nreduced $\\chi^2$ & ${}$ & \\\\\n$N$ & ${}$ & \\\\\n\\hline\n\\end{{tabular}}\n",
                    latex_number(self.r_squared),
                    latex_number(self.reduced_chi2),
                    self.points
                ));
            }
        }
        out
    }

    fn nonparametric_text(&self, stats: &[(&str, f64)], format: ParamFormat) -> String {
        let mut out = match format {
            ParamFormat::Text => format!("{}\n", self.formula),
            ParamFormat::Tsv => String::from("Statistic\tValue\n"),
            ParamFormat::Latex => String::from("\\begin{tabular}{lr}\nStatistic & Value \\\\\n"),
        };
        for &(name, value) in stats {
            match format {
                ParamFormat::Text => out.push_str(&format!("{name} = {}\n", fmt(value))),
                ParamFormat::Tsv => out.push_str(&format!("{name}\t{}\n", fmt(value))),
                ParamFormat::Latex => {
                    let name = if name == "R²" { "$R^2$" } else { name };
                    out.push_str(&format!("{name} & ${}$ \\\\\n", latex_number(value)));
                }
            }
        }
        if format == ParamFormat::Latex {
            out.push_str("\\end{tabular}\n");
        }
        out
    }

    /// The text of a result box on a graph: function, equation, parameters, R².
    pub fn box_text(&self) -> String {
        if let Some(stats) = &self.nonparametric {
            return self.nonparametric_text(stats, ParamFormat::Text);
        }
        let mut lines = vec![self.function.clone(), format!("y = {}", self.formula)];
        for (i, p) in self.parameters.iter().enumerate() {
            lines.push(format!("{} = {}", p.name, value_text(p, self.unit(i))));
        }
        lines.push(format!("R² = {}", fmt(self.r_squared)));
        lines.join("\n")
    }
}

/// The unit of parameter `name` of `function` when X is in `x` and Y in `y` (empty: none
/// or not known). The units come from the library function's definition
/// ([`FitFunction::param_units`](novaplot_analysis::library::FitFunction::param_units)): the
/// area of a Gauss peak is in Y·X, that of the amplitude form in Y, a rate in 1/X, the slope
/// of a line in Y/X. User functions and unknown names have none.
pub fn parameter_unit(function: &str, name: &str, x: &str, y: &str) -> String {
    by_id(function)
        .and_then(|f| f.param_unit(name))
        .map_or_else(String::new, |u| u.of(x, y))
}

/// A fit kept in the project, found from its fitted curve ([`Session::kept_fit`]).
#[derive(Debug, Clone, PartialEq)]
pub struct KeptFit {
    /// Index of the report sheet.
    pub report: usize,
    /// The fitted data curve as (graph, layer, plot), if it still exists.
    pub source: Option<(usize, usize, usize)>,
    /// Settings available in the report (function, weighting and X range).
    pub request: FitRequest,
    /// The results.
    pub summary: FitSummary,
}

fn meta<'a>(wb: &'a Workbook, key: &str) -> Option<&'a str> {
    wb.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Column `long` of `wb`.
fn col<'a>(wb: &'a Workbook, long: &str) -> Option<&'a Column> {
    wb.columns.iter().find(|c| c.meta.long_name == long)
}

/// Cell `i` of `c` as text (empty for missing).
fn cell_text(c: &Column, i: usize) -> String {
    match c.get(i) {
        Ok(v) if !c.is_missing(i) => v.to_string(),
        _ => String::new(),
    }
}

/// The weighting a report states (see `weighting_label`).
fn parse_weighting(s: &str) -> FitWeighting {
    s.strip_prefix("instrumental (column ")
        .and_then(|r| r.strip_suffix(')'))
        .map_or(FitWeighting::None, |c| FitWeighting::Instrumental(c.into()))
}

/// The X range a report states (`a … b`).
fn parse_range(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(" … ")?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// Layer and plot from a report's `source` text (`…, layer:L/plot:P)`).
fn parse_layer_plot(source: &str) -> Option<(usize, usize)> {
    let at = source.rfind(", layer:")?;
    let rest = &source[at + ", layer:".len()..];
    let (l, p) = rest.split_once("/plot:")?;
    Some((l.parse().ok()?, p.trim_end_matches(')').parse().ok()?))
}

/// The units of the X and Y column of plot `plot` in layer `layer` of graph `graph` of
/// `project`.
pub(crate) fn plot_units_of(
    project: &crate::Project,
    graph: usize,
    layer: usize,
    plot: usize,
) -> (String, String) {
    let Some(p) = project
        .graphs
        .get(graph)
        .and_then(|g| g.layers.get(layer))
        .and_then(|l| l.plots.get(plot))
    else {
        return Default::default();
    };
    let unit = |sheet: &str, c: &str| {
        project
            .column(sheet, c)
            .map(|c| c.meta.units.clone())
            .unwrap_or_default()
    };
    (unit(p.x_sheet(), &p.x_column), unit(&p.source, &p.y_column))
}

impl Session {
    /// The units of the X and Y column of plot `plot` in layer `layer` of graph `graph`.
    pub(crate) fn plot_units(&self, graph: usize, layer: usize, plot: usize) -> (String, String) {
        plot_units_of(&self.project, graph, layer, plot)
    }

    /// Index of the report sheet of the fitted curve `plot` (layer `layer`, graph `graph`),
    /// if it is one.
    fn fit_report_of(&self, graph: usize, layer: usize, plot: usize) -> Option<usize> {
        let p = self
            .project
            .graphs
            .get(graph)?
            .layers
            .get(layer)?
            .plots
            .get(plot)?;
        let curve = self.project.source_sheet(&p.source)?;
        if !is_fit_sheet(curve) {
            return None;
        }
        if let Some(record) = self.project.operations.iter().find(|r| {
            r.op == "fit"
                && r.options["mode"] == "single"
                && r.output_sheets.get(1) == Some(&curve.doc.id)
        }) {
            return self.project.sheet_pos(*record.output_sheets.first()?);
        }
        // Projects saved before fits were recorded paired the sheets by name.
        let at = curve.name.rfind("FitNLCurve")?;
        let report = format!(
            "{}FitNL{}",
            &curve.name[..at],
            &curve.name[at + "FitNLCurve".len()..]
        );
        self.project.workbooks.iter().position(|w| w.name == report)
    }

    /// Whether plot `plot` in layer `layer` of graph `graph` is a fitted curve whose report
    /// still exists.
    pub fn is_fitted_curve(&self, graph: usize, layer: usize, plot: usize) -> bool {
        self.fit_report_of(graph, layer, plot).is_some()
    }

    /// The kept fit whose fitted curve is plot `plot` in layer `layer` of graph `graph`,
    /// read back from its report sheet.
    pub fn kept_fit(&self, graph: usize, layer: usize, plot: usize) -> OpResult<KeptFit> {
        let report = self.fit_report_of(graph, layer, plot).ok_or(
            "The selected curve is not a fitted curve. Select the curve a fit added (or fit it first).",
        )?;
        let wb = &self.project.workbooks[report];
        let function = meta(wb, "function").unwrap_or_default().to_owned();
        let formula = meta(wb, "formula")
            .unwrap_or_default()
            .trim_start_matches("y = ")
            .to_owned();
        let missing = || format!("The fit report {} is incomplete.", wb.name);
        let names = col(wb, "Parameter");
        let nonparametric =
            novaplot_analysis::fit::nonparametric::NonparametricKind::from_id(&function).is_some();
        if names.is_none() && !nonparametric {
            return Err(missing());
        }
        let num = |long: &str, i: usize| {
            col(wb, long)
                .and_then(|c| c.analysis_values().get(i).copied())
                .unwrap_or(f64::NAN)
        };
        let mut parameters = Vec::new();
        let names = names
            .into_iter()
            .flat_map(|c| (0..c.len()).map(move |i| cell_text(c, i)));
        for (i, name) in names.enumerate() {
            if name.is_empty() {
                break;
            }
            let (std_error, t_value) = (num("Standard Error", i), num("t-Value", i));
            parameters.push(FitParameter {
                name,
                value: num("Value", i),
                std_error,
                t_value,
                prob: num("Prob>|t|", i),
                lcl: num("LCL", i),
                ucl: num("UCL", i),
                fixed: std_error == 0.0 && t_value.is_nan(),
            });
        }
        let stat = |name: &str| {
            let names = col(wb, "Statistic")?;
            (0..names.len())
                .find(|&i| cell_text(names, i) == name)
                .map(|i| num("Statistic Value", i))
        };
        let source = meta(wb, GRAPH_ID_KEY)
            .and_then(|id| id.parse().ok())
            .and_then(|id| self.project.graph_pos(novaplot_core::DocId(id)))
            .zip(meta(wb, "source").and_then(parse_layer_plot))
            .map(|(g, (l, p))| (g, l, p))
            .filter(|&(g, l, p)| {
                self.project.graphs[g]
                    .layers
                    .get(l)
                    .is_some_and(|ly| p < ly.plots.len())
            });
        let (x_unit, y_unit) =
            source.map_or_else(Default::default, |(g, l, p)| self.plot_units(g, l, p));
        let request = FitRequest {
            function: function.clone(),
            params: None,
            weights: parse_weighting(meta(wb, "weighting").unwrap_or("none")),
            x_range: meta(wb, "x range").and_then(parse_range),
            center_scale: meta(wb, "center and scale") == Some("true"),
            smoothing: stat("Smoothing p"),
            ..Default::default()
        };
        let x_unit = if request.center_scale { "" } else { &x_unit };
        Ok(KeptFit {
            report,
            source,
            request,
            summary: FitSummary {
                units: parameters
                    .iter()
                    .map(|p| parameter_unit(&function, &p.name, x_unit, &y_unit))
                    .collect(),
                function,
                formula,
                parameters,
                r_squared: stat("R-Square (COD)").unwrap_or(f64::NAN),
                reduced_chi2: stat("Reduced Chi-Sqr").unwrap_or(f64::NAN),
                aic: stat("AIC").unwrap_or(f64::NAN),
                bic: stat("BIC").unwrap_or(f64::NAN),
                points: stat("Number of Points").map_or(0, |n| n as usize),
                nonparametric: nonparametric.then(|| {
                    [
                        ("SSE", "Residual Sum of Squares"),
                        ("R²", "R-Square (COD)"),
                        ("RMSE", "RMSE"),
                        ("Points", "Number of Points"),
                        (
                            "Effective degrees of freedom",
                            "Effective Degrees of Freedom",
                        ),
                        ("Smoothing p", "Smoothing p"),
                    ]
                    .into_iter()
                    .filter_map(|(name, key)| stat(key).map(|v| (name, v)))
                    .collect()
                }),
            },
        })
    }

    /// The operation that produced the fit report (older projects have only the report).
    pub(crate) fn fit_record_of_report(&self, report: usize) -> Option<usize> {
        let id = self.project.workbooks.get(report)?.doc.id;
        self.project
            .operations
            .iter()
            .position(|r| r.op == "fit" && r.output_sheets.contains(&id))
    }

    /// The summary of row `row` of the workbench's table of fits.
    pub fn workbench_summary(&self, row: usize) -> OpResult<FitSummary> {
        let w = self
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let t = w
            .rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        let (x, y) = self
            .project
            .graph_pos(w.target.graph)
            .map_or_else(Default::default, |g| {
                self.plot_units(g, w.target.layer, w.target.plot)
            });
        Ok(FitSummary::of_trial(t, &x, &y))
    }

    /// The fit the selection stands for: the selected fitted curve, else the row shown in
    /// detail in the workbench.
    pub fn selected_fit_summary(&self) -> OpResult<FitSummary> {
        if let Some((g, l, p)) = self.selected_plot()
            && self.is_fitted_curve(g, l, p)
        {
            return Ok(self.kept_fit(g, l, p)?.summary);
        }
        match self.fit_workbench.as_ref().and_then(|w| w.current) {
            Some(row) => self.workbench_summary(row),
            None => Err(
                "Select a fitted curve (right-click it) or a row of the table of fits first."
                    .into(),
            ),
        }
    }

    /// Ticks (`show`) or unticks row `row` of the table: ticked rows are drawn in the
    /// workbench's curve panel.
    pub fn workbench_show(&mut self, row: usize, show: bool) -> OpResult<()> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        if row >= w.rows.len() {
            return Err(format!("The table of fits has no row {row}."));
        }
        w.shown.retain(|&r| r != row);
        if show {
            w.shown.push(row);
            w.shown.sort_unstable();
        }
        Ok(())
    }

    /// Makes the request of row `row` the current request (to vary it and fit again) and
    /// shows the row in detail. Returns the function id.
    pub fn workbench_duplicate(&mut self, row: usize) -> OpResult<String> {
        let w = self
            .fit_workbench
            .as_mut()
            .ok_or("The fit workbench is not open.")?;
        if matches!(w.mode, crate::FitMode::Global | crate::FitMode::Surface) {
            let t = w
                .mode_rows
                .get(row)
                .filter(|t| t.options.mode == w.options.mode)
                .ok_or_else(|| format!("The table of fits has no row {row} in this mode."))?;
            w.options = t.options.clone();
            w.mode_row = Some(row);
            return Ok(w.options.function.clone());
        }
        let t = w
            .rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        w.request = t.request.clone();
        w.request.comparison.name.clear();
        w.excluded.clone_from(&w.request.excluded);
        w.points = Ok(t.points);
        w.current = Some(row);
        Ok(w.request.function.clone())
    }

    /// Adds a text box with the equation and the parameters of the fit whose fitted curve is
    /// plot `plot` (layer `layer`, graph `graph`) to the graph, beside the curve's highest
    /// point, as one undo step. Returns the index of the text.
    pub fn add_fit_result_box(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
    ) -> OpResult<usize> {
        let kept = self.kept_fit(graph, layer, plot)?;
        let g = &self.project.graphs[graph];
        let ly = &g.layers[layer];
        let p = &ly.plots[plot];
        // Where along X the curve is highest (the curve sheet's X is an even grid).
        let ys = self
            .project
            .column(&p.source, &p.y_column)
            .map(Column::analysis_values)
            .unwrap_or_default();
        let finite = ys.iter().filter(|v| v.is_finite()).count().max(1);
        let peak = ys
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map_or(0.5, |(i, _)| i as f64 / finite as f64);
        // In the upper quarter of the layer, on the side away from the peak.
        let fx = if peak < 0.5 { 0.75 } else { 0.27 };
        // Below earlier result boxes at the same place.
        let x = ly.left + ly.width * fx;
        let mut y = ly.top + ly.height * 0.22;
        let step = ly.height * 0.3;
        while g
            .annotations
            .iter()
            .any(|a| (a.x - x).abs() < 1.0 && (a.y - y).abs() < 1.0)
        {
            y += step;
        }
        // The first line says which fit it is: "Gauss fit of B".
        let data = kept.source.map_or_else(
            || p.display_name(&self.project),
            |(g, l, i)| self.project.graphs[g].layers[l].plots[i].display_name(&self.project),
        );
        let body = kept.summary.box_text();
        let rest = body.split_once('\n').map_or("", |(_, r)| r);
        let text = TextLabel {
            text: format!(
                "{}\n{rest}",
                crate::fitting::fit_title(&kept.summary.function, &data)
            ),
            x,
            y,
            font: novaplot_plot::Font::sized(8.0),
            ..TextLabel::default()
        };
        self.activate_graph(graph);
        self.transact("Add fit result box", None, |s| {
            let texts = &mut s.project.graphs[graph].annotations;
            texts.push(text);
            let i = texts.len() - 1;
            s.selection = ObjectPath::parse(&format!("text:{i}"));
            Ok(i)
        })
    }

    /// The model the fit commands of a layer use for the selected plot: that of a selected
    /// fitted curve, else the workbench's current request if the workbench fits a curve of
    /// the same layer.
    fn layer_fit_request(&self, graph: usize, layer: usize, plot: usize) -> OpResult<FitRequest> {
        if self.is_fitted_curve(graph, layer, plot) {
            return Ok(self.kept_fit(graph, layer, plot)?.request);
        }
        let id = self.project.graphs[graph].doc.id;
        match &self.fit_workbench {
            Some(w) if w.target.graph == id && w.target.layer == layer => Ok(w.request.clone()),
            _ => Err(
                "Select a fitted curve to fit its model to every plot of the layer (or open the fit workbench on a curve of the layer)."
                    .into(),
            ),
        }
    }

    /// Fits `request` to every data plot of layer `layer` of graph `graph` (fitted curves
    /// are skipped) and writes one summary sheet `FitAll1` with one row per plot (name,
    /// status, each parameter with its error, R², reduced χ², AIC, BIC, N) into the book of
    /// the layer's first plot, as one undo step. Plots that cannot be fitted get a row with
    /// the reason. Returns the sheet's index and a message.
    pub fn fit_layer(
        &mut self,
        graph: usize,
        layer: usize,
        request: &FitRequest,
    ) -> OpResult<(usize, String)> {
        let ly = self
            .graph(graph)?
            .layers
            .get(layer)
            .ok_or_else(|| format!("The graph has no layer {layer}."))?;
        let plots: Vec<usize> = (0..ly.plots.len())
            .filter(|&p| {
                self.project
                    .source_sheet(&ly.plots[p].source)
                    .is_some_and(|s| !is_fit_sheet(s))
            })
            .collect();
        let mut rows = Vec::new();
        for &p in &plots {
            let name = ly.plots[p].display_name(&self.project);
            rows.push((name, self.fit_try(graph, layer, p, request)));
        }
        let Some(first) = rows.iter().find_map(|(_, r)| r.as_ref().ok()) else {
            return Err(match rows.first() {
                Some((name, Err(e))) => {
                    format!("No plot of the layer could be fitted ({name}: {e})")
                }
                _ => "The layer has no data plot to fit.".into(),
            });
        };
        let names: Vec<String> = first.parameters.iter().map(|p| p.name.clone()).collect();
        let (function, formula) = (first.function.clone(), first.formula.clone());
        // Units of the parameters from the first fitted plot's columns.
        let (x_unit, y_unit) = rows
            .iter()
            .zip(&plots)
            .find(|(r, _)| r.1.is_ok())
            .map_or_else(Default::default, |(_, &p)| self.plot_units(graph, layer, p));
        let fitted = rows.iter().filter(|(_, r)| r.is_ok()).count();

        let book = self
            .project
            .source_index(&ly.plots[plots[0]].source)
            .expect("checked above");
        let book_name = self.project.workbooks[book].book_name().to_owned();
        let sheets = self.project.sheets_of(book);
        let taken: Vec<String> = sheets
            .iter()
            .map(|&i| self.project.workbooks[i].sheet_name().to_owned())
            .collect();
        let k = (1..)
            .find(|k| !taken.contains(&format!("FitAll{k}")))
            .expect("a free number");
        let at = sheets.iter().max().map_or(0, |m| m + 1);
        let name = sheet_address(&book_name, &format!("FitAll{k}"));

        let num = |f: &dyn Fn(&FitTrial) -> f64| -> Vec<f64> {
            rows.iter()
                .map(|(_, r)| r.as_ref().map_or(f64::NAN, f))
                .collect()
        };
        let mut columns = vec![
            column(
                0,
                "Plot",
                ColumnRole::Label,
                Column::from_text(rows.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()),
            ),
            column(
                1,
                "Status",
                ColumnRole::Label,
                Column::from_text(
                    rows.iter()
                        .map(|(_, r)| match r {
                            Ok(_) => "fitted".to_owned(),
                            Err(e) => e.clone(),
                        })
                        .collect::<Vec<_>>(),
                ),
            ),
        ];
        for (j, n) in names.iter().enumerate() {
            let at = |f: fn(&FitParameter) -> f64| {
                move |t: &FitTrial| t.parameters.get(j).map_or(f64::NAN, f)
            };
            let short = columns.len();
            let unit = parameter_unit(&function, n, &x_unit, &y_unit);
            columns.push(column(
                short,
                n,
                ColumnRole::Y,
                Column::from_f64(num(&at(|p| p.value))),
            ));
            columns.push(column(
                short + 1,
                &format!("{n} Error"),
                ColumnRole::YErr,
                Column::from_f64(num(&at(|p| p.std_error))),
            ));
            columns[short].meta.units = unit.clone();
            columns[short + 1].meta.units = unit;
        }
        type Stat = fn(&FitTrial) -> f64;
        let stats: [(&str, Stat); 5] = [
            ("R-Square (COD)", |t| t.result.r_squared),
            ("Reduced Chi-Sqr", |t| t.result.reduced_chi2),
            ("AIC", |t| t.result.aic),
            ("BIC", |t| t.result.bic),
            ("Number of Points", |t| t.points as f64),
        ];
        for (long, f) in stats {
            let short = columns.len();
            columns.push(column(
                short,
                long,
                ColumnRole::Y,
                Column::from_f64(num(&f)),
            ));
        }
        let mut sheet = crate::empty_workbook(&name);
        sheet.columns = columns;
        sheet.metadata = vec![
            ("function".into(), function.clone()),
            ("formula".into(), format!("y = {formula}")),
            (
                "layer".into(),
                format!("{}, layer {}", self.project.graphs[graph].name, layer + 1),
            ),
            (
                "weighting".into(),
                crate::fitting::weighting_label(&request.weights),
            ),
        ];
        if let Some((a, b)) = request.x_range {
            sheet
                .metadata
                .push(("x range".into(), format!("{a} … {b}")));
        }
        self.transact("Fit all plots of the layer", None, |s| {
            s.project.workbooks.insert(at, sheet);
            Ok(())
        })?;
        if let Some(b) = self.active_book.filter(|&b| b >= at) {
            self.active_book = Some(b + 1);
        }
        let msg = format!(
            "Fitted {function} to {fitted} of {} plot(s) of the layer; one row per plot in {name}.",
            rows.len()
        );
        Ok((at, msg))
    }

    /// Opens the workbench on the data curve of the fit whose fitted curve is plot `plot`
    /// (layer `layer`, graph `graph`), with that fit's request as the current one, to fit it
    /// again with other settings.
    pub fn workbench_refit(&mut self, graph: usize, layer: usize, plot: usize) -> OpResult<String> {
        let kept = self.kept_fit(graph, layer, plot)?;
        let (g, l, p) = kept
            .source
            .ok_or("The curve this fit was made from no longer exists.")?;
        let request = if let Some(record) = self.fit_record_of_report(kept.report) {
            let options: crate::operations::FitOptions =
                crate::operations::read_options(&self.project.operations[record].options)?;
            options.request()
        } else {
            kept.request
        };
        self.workbench_open(g, l, p, &request.function)?;
        if let Some(w) = self.fit_workbench.as_mut() {
            w.excluded.clone_from(&request.excluded);
            w.request = request;
            w.model_picked = true;
        }
        self.workbench_recount();
        Ok(format!(
            "The fit workbench shows the data of this {} fit; change the settings and fit again.",
            kept.summary.function
        ))
    }

    /// The model commands of fit results (`analysis.fit_copy_*`, `analysis.fit_result_box`,
    /// `analysis.fit_layer`, `analysis.fit_refit`); `None` for other ids. The copy commands
    /// return the copied text (the window puts it on the clipboard).
    pub(crate) fn run_fit_results(&mut self, id: &str) -> Option<OpResult> {
        let format = match id {
            "analysis.fit_copy_text" => Some(ParamFormat::Text),
            "analysis.fit_copy_tsv" => Some(ParamFormat::Tsv),
            "analysis.fit_copy_latex" => Some(ParamFormat::Latex),
            _ => None,
        };
        if let Some(f) = format {
            return Some(self.selected_fit_summary().map(|s| s.to_text(f)));
        }
        if !matches!(
            id,
            "analysis.fit_result_box" | "analysis.fit_layer" | "analysis.fit_refit"
        ) {
            return None;
        }
        let Some((g, l, p)) = self.selected_plot() else {
            return Some(Err(
                "Select a fitted curve first (click it in the graph).".into()
            ));
        };
        Some(match id {
            "analysis.fit_result_box" => self
                .add_fit_result_box(g, l, p)
                .map(|_| "Added a result box with the equation and the parameters.".into()),
            "analysis.fit_layer" => self
                .layer_fit_request(g, l, p)
                .and_then(|r| self.fit_layer(g, l, &r))
                .map(|(_, m)| m),
            _ => self.workbench_refit(g, l, p),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn request(f: &str) -> FitRequest {
        FitRequest {
            function: f.into(),
            ..FitRequest::default()
        }
    }

    /// The demo project with a Gauss fit kept on its measured curve (plot 1); the fitted
    /// curve is plot 3 and selected.
    fn fitted() -> Session {
        let mut s = Session::new(Project::demo());
        s.fit_plot(0, 0, 1, &request("Gauss")).unwrap();
        s.select(0, ObjectPath::parse("layer:0/plot:3")).unwrap();
        s
    }

    /// The workbench with Gauss, ExpDec1 and Line tried on the demo's measured curve.
    fn three_rows() -> Session {
        let mut s = Session::new(Project::demo());
        s.workbench_open(0, 0, 1, "Gauss").unwrap();
        for f in ["Gauss", "ExpDec1", "Line"] {
            s.workbench_try(request(f)).unwrap();
        }
        s
    }

    #[test]
    fn table_sorts_by_each_column_and_reverses() {
        let s = three_rows();
        let w = s.fit_workbench.as_ref().unwrap();
        let by_aic = w.sorted_rows(FitColumn::Aic, false);
        let aic: Vec<f64> = by_aic.iter().map(|&r| w.rows[r].result.aic).collect();
        assert!(aic.windows(2).all(|p| p[0] <= p[1]), "{aic:?}");
        assert_eq!(by_aic[0], w.best_by_aic().unwrap());
        let mut rev = w.sorted_rows(FitColumn::Aic, true);
        rev.reverse();
        assert_eq!(rev, by_aic);
        assert_eq!(w.sorted_rows(FitColumn::DeltaAic, false), by_aic);
        let names: Vec<&str> = w
            .sorted_rows(FitColumn::Function, false)
            .into_iter()
            .map(|r| w.rows[r].function.as_str())
            .collect();
        assert_eq!(names, ["ExpDec1", "Gauss", "Line"]);
        // ΔAIC: 0 for the best, positive for the others.
        assert_eq!(w.delta_aic(by_aic[0]), 0.0);
        assert!(w.delta_aic(by_aic[2]) > 0.0);
        assert!(w.delta_aic(9).is_nan());
        assert_eq!(w.sorted_rows(FitColumn::Params, false).len(), 3);
    }

    #[test]
    fn ticked_rows_follow_removal_and_duplicate_sets_the_request() {
        let mut s = three_rows();
        s.workbench_show(0, true).unwrap();
        s.workbench_show(2, true).unwrap();
        s.workbench_show(2, true).unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().shown, [0, 2]);
        s.workbench_remove(1).unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().shown, [0, 1]);
        s.workbench_remove(0).unwrap();
        assert_eq!(s.fit_workbench.as_ref().unwrap().shown, [0]);
        s.workbench_show(0, false).unwrap();
        assert!(s.fit_workbench.as_ref().unwrap().shown.is_empty());
        assert!(s.workbench_show(5, true).is_err());

        let mut s = three_rows();
        let ranged = FitRequest {
            x_range: Some((1.0, 8.0)),
            ..request("Gauss")
        };
        s.workbench_try(ranged.clone()).unwrap();
        s.workbench_try(request("ExpDec1")).unwrap();
        assert_eq!(s.workbench_duplicate(3).unwrap(), "Gauss");
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!(w.request, ranged);
        assert_eq!(w.current, Some(3));
        assert_eq!(w.rows.len(), 5, "no fit is added");
    }

    /// Parameters of a kept fit are read back from its report: the same values as the fit.
    #[test]
    fn kept_fit_reads_the_report_back() {
        let mut s = Session::new(Project::demo());
        let out = s.fit_plot(0, 0, 1, &request("Gauss")).unwrap();
        assert_eq!(out.curve_plot, ObjectPath::parse("layer:0/plot:3"));
        assert!(s.is_fitted_curve(0, 0, 3));
        assert!(!s.is_fitted_curve(0, 0, 1));
        let k = s.kept_fit(0, 0, 3).unwrap();
        assert_eq!(k.report, out.report_sheet);
        assert_eq!(k.source, Some((0, 0, 1)));
        assert_eq!(k.request, request("Gauss"));
        assert_eq!(k.summary.parameters, out.parameters);
        assert_eq!(k.summary.r_squared, out.result.r_squared);
        assert_eq!(k.summary.aic, out.result.aic);
        assert_eq!(k.summary.points, out.result.n_used);
        // The demo's X is in s and Y in mV.
        let unit = |n: &str| {
            let i = k
                .summary
                .parameters
                .iter()
                .position(|p| p.name == n)
                .unwrap();
            k.summary.units[i].clone()
        };
        assert_eq!(
            (unit("xc"), unit("y0"), unit("A")),
            ("s".into(), "mV".into(), "mV·s".into())
        );
        assert!(
            s.kept_fit(0, 0, 1)
                .unwrap_err()
                .contains("not a fitted curve")
        );
    }

    #[test]
    fn copied_texts_have_value_error_and_units() {
        let summary = FitSummary {
            function: "ExpDec1".into(),
            formula: "y0 + A1*exp(-x/t1)".into(),
            parameters: ["y0", "A1", "t1"]
                .iter()
                .zip([0.5, 2.0, 1.5e-5])
                .map(|(n, v)| FitParameter {
                    name: (*n).into(),
                    value: v,
                    std_error: v / 100.0,
                    t_value: 100.0,
                    prob: 0.0,
                    lcl: v,
                    ucl: v,
                    fixed: false,
                })
                .collect(),
            units: vec!["mV".into(), "mV".into(), "s".into()],
            r_squared: 0.99,
            reduced_chi2: 1.25,
            aic: -10.0,
            bic: -8.0,
            points: 50,
            nonparametric: None,
        };
        assert_eq!(
            summary.to_text(ParamFormat::Text),
            "ExpDec1: y = y0 + A1*exp(-x/t1)\ny0 = 0.5 ± 0.005 mV\nA1 = 2 ± 0.02 mV\n\
             t1 = 1.50000e-5 ± 1.50000e-7 s\nR² = 0.99, reduced χ² = 1.25, N = 50\n"
        );
        let tsv = summary.to_text(ParamFormat::Tsv);
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines[0], "Parameter\tValue\tStandard Error\tUnit");
        assert_eq!(lines[1], "y0\t0.5\t0.005\tmV");
        assert_eq!(lines[4], "R²\t0.99\t\t");
        assert_eq!(lines.len(), 9);
        let tex = summary.to_text(ParamFormat::Latex);
        assert!(
            tex.contains("$y_{0}$ & $0.5 \\pm 0.005$ & mV \\\\"),
            "{tex}"
        );
        assert!(
            tex.contains("$1.50000\\times10^{-5} \\pm 1.50000\\times10^{-7}$"),
            "{tex}"
        );
        assert!(tex.starts_with("% ExpDec1") && tex.ends_with("\\end{tabular}\n"));
        assert_eq!(latex_name("tau"), "\\tau");
        assert_eq!(latex_text("10% µm_x"), "10\\% \\textmu{}m\\_x");
        let fixed = FitParameter {
            fixed: true,
            ..summary.parameters[0].clone()
        };
        assert_eq!(value_text(&fixed, ""), "0.5 (fixed)");
    }

    #[test]
    fn units_follow_the_model_definition() {
        assert_eq!(parameter_unit("Gauss", "xc", "s", "V"), "s");
        assert_eq!(parameter_unit("Gauss", "w", "s", "V"), "s");
        assert_eq!(parameter_unit("Gauss", "A", "s", "V"), "V·s");
        assert_eq!(parameter_unit("Gauss", "y0", "s", "V"), "V");
        assert_eq!(parameter_unit("ExpDec1", "A1", "s", "V"), "V");
        assert_eq!(parameter_unit("ExpDec1", "t1", "s", "V"), "s");
        assert_eq!(parameter_unit("Poly", "B", "s", "V"), "");
        assert_eq!(parameter_unit("Gauss", "A", "", ""), "");
        // Not guessed from the name: the same name has the unit its model gives it.
        assert_eq!(parameter_unit("GaussAmp", "A", "s", "V"), "V");
        assert_eq!(parameter_unit("Line", "B", "s", "V"), "V/s");
        assert_eq!(parameter_unit("Exponential", "R0", "s", "V"), "1/s");
        assert_eq!(parameter_unit("Power", "A", "s", "V"), "");
        assert_eq!(parameter_unit("user:decay", "A", "s", "V"), "");
    }

    /// Copy commands: of the selected fitted curve, else of the workbench's current row.
    #[test]
    fn copy_commands_use_the_selection() {
        let mut s = fitted();
        let text = s.execute("analysis.fit_copy_text").unwrap();
        assert!(text.starts_with("Gauss: y = "), "{text}");
        assert!(
            text.contains("xc = ") && text.contains(" ± ") && text.contains(" s\n"),
            "{text}"
        );
        assert!(
            s.execute("analysis.fit_copy_tsv")
                .unwrap()
                .contains("\tStandard Error\t")
        );
        assert!(
            s.execute("analysis.fit_copy_latex")
                .unwrap()
                .contains("\\begin{tabular}")
        );

        s.select(0, ObjectPath::parse("layer:0/plot:1")).unwrap();
        assert!(s.execute("analysis.fit_copy_text").is_err());
        s.workbench_open(0, 0, 1, "Line").unwrap();
        s.workbench_try(request("Line")).unwrap();
        let text = s.execute("analysis.fit_copy_text").unwrap();
        assert!(text.starts_with("Line: "), "{text}");
    }

    #[test]
    fn result_box_is_one_undo_step_next_to_the_curve() {
        let mut s = fitted();
        let before = s.project.clone();
        let steps = s.history.undo_len();
        s.execute("analysis.fit_result_box").unwrap();
        assert_eq!(s.history.undo_len(), steps + 1);
        let g = &s.project.graphs[0];
        let t = g.annotations.last().unwrap();
        assert!(t.text.starts_with("Gauss fit of "), "{}", t.text);
        assert!(t.text.lines().nth(1).unwrap().starts_with("y = "));
        assert!(t.text.contains("xc = ") && t.text.contains("R² = "));
        let l = &g.layers[0];
        assert!(t.x > l.left && t.x < l.left + l.width);
        assert!(t.y > l.top && t.y < l.top + l.height);
        assert_eq!(
            s.selection,
            ObjectPath::parse(&format!("text:{}", g.annotations.len() - 1))
        );
        // A second box does not cover the first.
        s.select(0, ObjectPath::parse("layer:0/plot:3")).unwrap();
        s.execute("analysis.fit_result_box").unwrap();
        let n = s.project.graphs[0].annotations.len();
        let (a, b) = (
            &s.project.graphs[0].annotations[n - 2],
            &s.project.graphs[0].annotations[n - 1],
        );
        assert!(b.y > a.y);
        s.execute("edit.undo").unwrap();
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }

    /// Fit all plots of the layer: one summary row per data plot, the fitted curve skipped,
    /// the same numbers as fitting each plot alone; one undo step.
    #[test]
    fn fit_layer_writes_one_row_per_plot() {
        let mut s = fitted();
        let before = s.project.clone();
        let msg = s.execute("analysis.fit_layer").unwrap();
        assert!(msg.contains("FitAll1"), "{msg}");
        assert_eq!(s.history.undo_len(), 2);
        let wb = s
            .project
            .workbooks
            .iter()
            .find(|w| w.name.ends_with("FitAll1"))
            .unwrap();
        assert_eq!(wb.rows(), 3, "plots 0 to 2, not the fitted curve");
        let xc = col(wb, "xc").unwrap().analysis_values();
        for (row, plot) in [(0, 0), (1, 1), (2, 2)] {
            match before_fit(&before, plot) {
                Some(t) => {
                    assert_eq!(cell_text(col(wb, "Status").unwrap(), row), "fitted");
                    assert_eq!(xc[row], t.parameters[1].value);
                }
                None => assert!(xc[row].is_nan()),
            }
        }
        let names: Vec<&str> = wb
            .columns
            .iter()
            .map(|c| c.meta.long_name.as_str())
            .collect();
        assert_eq!(&names[..4], ["Plot", "Status", "y0", "y0 Error"]);
        assert!(names.contains(&"AIC"));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);

        // Without a fitted curve: the workbench's model, if it fits a curve of this layer.
        s.select(0, ObjectPath::parse("layer:0/plot:1")).unwrap();
        assert!(s.execute("analysis.fit_layer").is_err());
        s.workbench_open(0, 0, 1, "Line").unwrap();
        let msg = s.execute("analysis.fit_layer").unwrap();
        assert!(msg.contains("Line"), "{msg}");
    }

    fn before_fit(project: &Project, plot: usize) -> Option<FitTrial> {
        Session::new(project.clone())
            .fit_try(0, 0, plot, &request("Gauss"))
            .ok()
    }

    #[test]
    fn refit_opens_the_workbench_with_the_fits_request() {
        let mut s = Session::new(Project::demo());
        let ranged = FitRequest {
            x_range: Some((0.5, 9.0)),
            ..request("Gauss")
        };
        s.fit_plot(0, 0, 1, &ranged).unwrap();
        s.select(0, ObjectPath::parse("layer:0/plot:3")).unwrap();
        let before = s.project.clone();
        s.execute("analysis.fit_refit").unwrap();
        let w = s.fit_workbench.as_ref().unwrap();
        assert_eq!((w.target.layer, w.target.plot), (0, 1));
        assert_eq!(w.request, ranged);
        assert!(w.rows.is_empty());
        assert_eq!(s.project, before, "nothing changes in the project");
    }
}
