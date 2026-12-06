//! Time series analyses (Statistics → Time series): autocorrelation, ARIMA, exponential
//! smoothing, decomposition and unit-root tests, one operation each (`timeseries.<kind>`).
//!
//! Each makes its report sheet (`Autocorrelation1`, …) and, except the unit-root tests, a data
//! sheet for its graphs (`AutocorrelationData1`, …). The graphs are not part of the operation:
//! [`Session::run_test`] adds them after the operation ran, reading the data sheet by name, so
//! they follow the results when the record runs again.
//!
//! The option names are those of [`StatOptions::set`], which reads and checks them.

use novaplot_analysis::stats::timeseries::{ArimaMethod, KpssNull};
use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::stat_models::GraphPlan;
use crate::stat_tests::{StatInput, StatOptions, StatTest, TestSpec, tables_to_columns};
use crate::{
    DecompositionMethod, OpResult, Project, Session, SmoothingModel, empty_workbook, sheet_address,
};

/// Estimation method of [`ArimaOptions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArimaEstimation {
    /// Conditional sum of squares for the start, then exact maximum likelihood.
    #[default]
    CssMl,
    /// Exact maximum likelihood.
    Ml,
    /// Conditional sum of squares.
    Css,
}

novaplot_core::choice_enum!(ArimaEstimation {
    CssMl => ("css_ml", "CSS, then exact ML"),
    Ml => ("ml", "Exact maximum likelihood"),
    Css => ("css", "Conditional sum of squares"),
});

/// Model of [`ExpSmoothingOptions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpSmoothingModel {
    /// Level only.
    Simple,
    /// Holt's linear trend.
    Holt,
    /// Holt's damped trend.
    Damped,
    /// Holt–Winters, additive season.
    #[default]
    Additive,
    /// Holt–Winters, multiplicative season.
    Multiplicative,
}

novaplot_core::choice_enum!(ExpSmoothingModel {
    Simple => ("simple", "Simple exponential smoothing"),
    Holt => ("holt", "Holt (linear trend)"),
    Damped => ("damped", "Holt (damped trend)"),
    Additive => ("additive", "Holt–Winters additive"),
    Multiplicative => ("multiplicative", "Holt–Winters multiplicative"),
});

/// Method of [`DecompositionOptions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecompositionKind {
    /// STL (loess), periodic seasonal component.
    #[default]
    Stl,
    /// Classical, `x = T + S + R`.
    Additive,
    /// Classical, `x = T · S · R`.
    Multiplicative,
}

novaplot_core::choice_enum!(DecompositionKind {
    Stl => ("stl", "STL (loess)"),
    Additive => ("additive", "Classical additive"),
    Multiplicative => ("multiplicative", "Classical multiplicative"),
});

/// Null hypothesis of the KPSS test in [`UnitRootOptions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KpssNullKind {
    /// Stationary around a level.
    #[default]
    Level,
    /// Stationary around a linear trend.
    Trend,
}

novaplot_core::choice_enum!(KpssNullKind {
    Level => ("level", "Level stationary"),
    Trend => ("trend", "Trend stationary"),
});

/// Options of [`AutocorrelationOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutocorrelationOptions {
    /// Largest lag; 0 = automatic (10·log₁₀ n).
    pub max_lag: i64,
    /// Confidence level of the white-noise band.
    pub conf_level: f64,
    /// Significance level of the Ljung–Box conclusion.
    pub alpha: f64,
}

impl Default for AutocorrelationOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default())
    }
}

impl AutocorrelationOptions {
    /// The options of the autocorrelation in `o`.
    pub fn from_stat(o: &StatOptions) -> Self {
        Self {
            max_lag: o.max_lag.map_or(0, int),
            conf_level: o.conf_level,
            alpha: o.alpha,
        }
    }
}

novaplot_core::inspectable!(AutocorrelationOptions, "Autocorrelation", "Options of the autocorrelation analysis of a time series.", {
    essentials ["max_lag", "conf_level", "alpha"]
    props {
        max_lag: "Largest lag", "Largest lag of the ACF and PACF; 0 chooses 10·log₁₀ n.", kind = PropKind::Int { min: 0, max: 100_000 }, section = Data;
        conf_level: "Confidence level", "Level of the white-noise band ±z/√n, between 0 and 1.", section = Data;
        alpha: "α", "Significance level of the Ljung–Box conclusion, between 0 and 1.", section = Data;
    }
    children {}
    lists {}
});

/// Options of [`ArimaOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArimaOptions {
    /// Autoregressive order.
    pub p: i64,
    /// Order of differencing.
    pub d: i64,
    /// Moving-average order.
    pub q: i64,
    /// Seasonal autoregressive order.
    pub seasonal_p: i64,
    /// Seasonal differencing.
    pub seasonal_d: i64,
    /// Seasonal moving-average order.
    pub seasonal_q: i64,
    /// Seasonal period (used when a seasonal order is set).
    pub period: i64,
    /// Estimation method.
    pub estimation: ArimaEstimation,
    /// Forecast horizon in steps.
    pub horizon: i64,
    /// Level of the prediction interval.
    pub conf_level: f64,
    /// Significance level of the coefficients in the conclusion.
    pub alpha: f64,
}

impl Default for ArimaOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default())
    }
}

impl ArimaOptions {
    /// The options of the ARIMA model in `o`.
    pub fn from_stat(o: &StatOptions) -> Self {
        let [p, d, q] = o.order.map(int);
        let [seasonal_p, seasonal_d, seasonal_q] = o.seasonal.map(int);
        Self {
            p,
            d,
            q,
            seasonal_p,
            seasonal_d,
            seasonal_q,
            period: int(o.period),
            estimation: match o.estimation {
                ArimaMethod::CssMl => ArimaEstimation::CssMl,
                ArimaMethod::Ml => ArimaEstimation::Ml,
                ArimaMethod::Css => ArimaEstimation::Css,
            },
            horizon: int(o.horizon),
            conf_level: o.conf_level,
            alpha: o.alpha,
        }
    }
}

novaplot_core::inspectable!(ArimaOptions, "ARIMA", "Options of the ARIMA(p,d,q)(P,D,Q)ₛ model and forecast of a time series.", {
    essentials ["p", "d", "q", "period", "horizon"]
    props {
        p: "p (AR order)", "Number of autoregressive terms: how many past values explain each value (0–10). The PACF of the series cutting off after lag p suggests p.", kind = PropKind::Int { min: 0, max: 10 }, section = Data;
        d: "d (differencing)", "How often the series is differenced before the model is fitted (0–10); 1 removes a linear trend, 2 a quadratic one.", kind = PropKind::Int { min: 0, max: 10 }, section = Data;
        q: "q (MA order)", "Number of moving-average terms: how many past random shocks explain each value (0–10). The ACF cutting off after lag q suggests q.", kind = PropKind::Int { min: 0, max: 10 }, section = Data;
        seasonal_p: "Seasonal P", "Seasonal autoregressive order; any seasonal order makes the model seasonal.", kind = PropKind::Int { min: 0, max: 10 }, section = Advanced;
        seasonal_d: "Seasonal D", "How often the series is differenced at the seasonal lag (one period), usually 0 or 1; removes a repeating seasonal pattern.", kind = PropKind::Int { min: 0, max: 10 }, section = Advanced;
        seasonal_q: "Seasonal Q", "Seasonal moving-average order: shocks one, two, … periods back (0–10).", kind = PropKind::Int { min: 0, max: 10 }, section = Advanced;
        period: "Period", "Length of the season in observations (seasonal model only), at least 2.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
        estimation: "Estimation", "CSS then exact ML (default), exact maximum likelihood, or conditional sum of squares.", section = Advanced;
        horizon: "Horizon", "Number of steps forecast after the end of the series.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
        conf_level: "Confidence level", "Level of the prediction interval, between 0 and 1.", section = Advanced;
        alpha: "α", "Significance level of the coefficients named in the conclusion.", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of [`ExpSmoothingOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExpSmoothingOptions {
    /// The model.
    pub model: ExpSmoothingModel,
    /// Seasonal period (Holt–Winters).
    pub period: i64,
    /// Forecast horizon in steps.
    pub horizon: i64,
    /// Level of the prediction interval.
    pub conf_level: f64,
}

impl Default for ExpSmoothingOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default())
    }
}

impl ExpSmoothingOptions {
    /// The options of the exponential smoothing in `o`.
    pub fn from_stat(o: &StatOptions) -> Self {
        Self {
            model: match o.smoothing {
                SmoothingModel::Simple => ExpSmoothingModel::Simple,
                SmoothingModel::Holt => ExpSmoothingModel::Holt,
                SmoothingModel::Damped => ExpSmoothingModel::Damped,
                SmoothingModel::Additive => ExpSmoothingModel::Additive,
                SmoothingModel::Multiplicative => ExpSmoothingModel::Multiplicative,
            },
            period: int(o.period),
            horizon: int(o.horizon),
            conf_level: o.conf_level,
        }
    }
}

novaplot_core::inspectable!(ExpSmoothingOptions, "Exponential smoothing", "Options of the exponential smoothing and forecast of a time series.", {
    essentials ["model", "period", "horizon", "conf_level"]
    props {
        model: "Model", "Simple (level only), Holt (linear trend), damped Holt, or Holt–Winters with an additive or multiplicative season.", section = Data;
        period: "Period", "Length of the season in observations (Holt–Winters).", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
        horizon: "Horizon", "Number of steps forecast after the end of the series.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
        conf_level: "Confidence level", "Level of the prediction interval, between 0 and 1.", section = Data;
    }
    children {}
    lists {}
});

/// Options of [`DecompositionOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecompositionOptions {
    /// The method.
    pub decomposition: DecompositionKind,
    /// Seasonal period.
    pub period: i64,
}

impl Default for DecompositionOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default())
    }
}

impl DecompositionOptions {
    /// The options of the decomposition in `o`.
    pub fn from_stat(o: &StatOptions) -> Self {
        Self {
            decomposition: match o.decomposition {
                DecompositionMethod::Stl => DecompositionKind::Stl,
                DecompositionMethod::Additive => DecompositionKind::Additive,
                DecompositionMethod::Multiplicative => DecompositionKind::Multiplicative,
            },
            period: int(o.period),
        }
    }
}

novaplot_core::inspectable!(DecompositionOptions, "Seasonal decomposition", "Options of the decomposition of a time series into trend, season and remainder.", {
    essentials ["decomposition", "period"]
    props {
        decomposition: "Method", "STL (loess, robust to outliers) or the classical decomposition by moving averages, additive or multiplicative.", section = Data;
        period: "Period", "Length of the season in observations.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
    }
    children {}
    lists {}
});

/// Options of [`UnitRootOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnitRootOptions {
    /// Null hypothesis of the KPSS test.
    pub kpss_null: KpssNullKind,
    /// Significance level of the conclusion.
    pub alpha: f64,
}

impl Default for UnitRootOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default())
    }
}

impl UnitRootOptions {
    /// The options of the unit-root tests in `o`.
    pub fn from_stat(o: &StatOptions) -> Self {
        Self {
            kpss_null: match o.kpss_null {
                KpssNull::Level => KpssNullKind::Level,
                KpssNull::Trend => KpssNullKind::Trend,
            },
            alpha: o.alpha,
        }
    }
}

novaplot_core::inspectable!(UnitRootOptions, "Unit-root tests", "Options of the ADF and KPSS unit-root tests of a time series.", {
    essentials ["kpss_null", "alpha"]
    props {
        kpss_null: "KPSS null", "Null hypothesis of the KPSS test: stationary around a level or around a linear trend.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
    }
    children {}
    lists {}
});

/// `v` as an option number.
fn int(v: usize) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// The analysis options of `options` (an options type of this file as JSON), read and checked
/// by [`StatOptions::set`].
pub(super) fn stat_options(options: &Json) -> OpResult<StatOptions> {
    let mut o = StatOptions::default();
    let Json::Object(map) = options else {
        return Err(format!("Options must be an object, got {options}."));
    };
    for (key, value) in map {
        let mut text = match value {
            Json::String(s) => s.clone(),
            v => v.to_string(),
        };
        // 0 is the automatic lag (an empty `max_lag`).
        if key == "max_lag" && text == "0" {
            text.clear();
        }
        o.set(key, &text)?;
    }
    Ok(o)
}

/// Report and data sheets of `test` on `inputs` with `o`.
pub(super) fn compute(
    project: &Project,
    inputs: &Inputs,
    test: StatTest,
    id: &str,
    o: &StatOptions,
    progress: &crate::jobs::Progress,
) -> OpResult<(Output, Vec<GraphPlan>)> {
    let (wb, cols, x) = inputs.resolve(project)?;
    let input = StatInput::Columns(cols.clone());
    let model = progress.analysis(0.0, 1.0, |p| {
        crate::timeseries_ops::compute_with_progress(wb, test, &input, x, o, Some(p))
    })?;
    let report = model.report;
    let pos = project
        .sheet_pos(inputs.sheet)
        .expect("the sheet was resolved");
    let taken: Vec<String> = project
        .sheets_of(pos)
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let free = |prefix: &str| {
        (1..)
            .map(|k| format!("{prefix}{k}"))
            .find(|s| !taken.contains(s))
            .expect("a free name")
    };
    let book = wb.book_name();
    let report_name = sheet_address(book, &free(test.sheet_prefix()));
    let input_names = cols
        .iter()
        .map(|&c| wb.columns[c].meta.short_name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let mut sheet = empty_workbook(&report_name);
    sheet.columns = tables_to_columns(&report.tables, &report.conclusion);
    sheet.metadata = vec![
        ("source".into(), wb.name.clone()),
        ("analysis".into(), test.label().into()),
        ("input".into(), input_names),
        ("conclusion".into(), report.conclusion.clone()),
    ];
    let mut sheets = vec![sheet];
    if let Some((prefix, columns)) = model.extra.data {
        // Run again, the report keeps its name: that of the latest record of this analysis
        // on these inputs (`run_test` corrects it for a new run).
        let source = project
            .operations
            .iter()
            .rev()
            .filter(|r| r.op == id && r.inputs == *inputs)
            .find_map(|r| project.sheet(*r.output_sheets.first()?))
            .map_or(report_name, |w| w.name.clone());
        let mut data = empty_workbook(&sheet_address(book, &free(prefix)));
        data.columns = columns;
        data.metadata = vec![("source".into(), source)];
        sheets.push(data);
    }
    Ok((
        Output {
            columns: Vec::new(),
            sheets,
            message: format!("{}: {}", test.label(), report.conclusion),
            warnings: Vec::new(),
        },
        model.extra.graphs,
    ))
}

/// An [`Operation`] for one time series analysis with options type `$options`.
macro_rules! time_series_op {
    ($(#[$doc:meta])* $op:ident, $options:ty, $test:expr, $id:literal, $description:literal) => {
        $(#[$doc])*
        pub struct $op;

        impl Operation for $op {
            fn id(&self) -> &'static str {
                $id
            }
            fn label(&self) -> &'static str {
                $test.label()
            }
            fn description(&self) -> &'static str {
                $description
            }
            fn default_options(&self) -> Json {
                serde_json::to_value(<$options>::default()).expect("options serialize")
            }
            fn options_schema(&self) -> TypeSchema {
                schema_of::<$options>()
            }
            fn compute(
                &self,
                project: &Project,
                inputs: &Inputs,
                options: &Json,
            ) -> OpResult<Output> {
                self.compute_with(project, inputs, options, &Default::default())
            }
            fn compute_with(&self, project: &Project, inputs: &Inputs, options: &Json, progress: &crate::jobs::Progress) -> OpResult<Output> {
                let options = read_options::<$options>(options)?;
                let o = stat_options(&serde_json::to_value(options).map_err(|e| e.to_string())?)?;
                Ok(compute(project, inputs, $test, $id, &o, progress)?.0)
            }
        }
    };
}

time_series_op!(
    /// ACF and PACF of a time series with the white-noise band and the Ljung–Box test.
    AutocorrelationOp,
    AutocorrelationOptions,
    StatTest::Autocorrelation,
    "timeseries.autocorrelation",
    "Autocorrelation (ACF, PACF) of a column in time order with the Ljung–Box test: a report sheet and a data sheet."
);

time_series_op!(
    /// ARIMA model of a time series with its forecast and prediction interval.
    ArimaOp,
    ArimaOptions,
    StatTest::Arima,
    "timeseries.arima",
    "ARIMA(p,d,q)(P,D,Q)ₛ model of a column in time order with forecast: a report sheet and a data sheet with fitted values, residuals and forecast."
);

time_series_op!(
    /// Exponential smoothing (simple, Holt, Holt–Winters) of a time series with its forecast.
    ExpSmoothingOp,
    ExpSmoothingOptions,
    StatTest::ExpSmoothing,
    "timeseries.smoothing",
    "Exponential smoothing (simple, Holt, damped, Holt–Winters) of a column in time order with forecast: a report sheet and a data sheet."
);

time_series_op!(
    /// Decomposition of a time series into trend, seasonal and remainder components.
    DecompositionOp,
    DecompositionOptions,
    StatTest::Decomposition,
    "timeseries.decomposition",
    "Seasonal decomposition (STL or classical) of a column in time order: a report sheet with the strengths and a data sheet with the components."
);

time_series_op!(
    /// Augmented Dickey–Fuller and KPSS unit-root tests of a time series.
    UnitRootOp,
    UnitRootOptions,
    StatTest::UnitRoot,
    "timeseries.unit_root",
    "Augmented Dickey–Fuller and KPSS unit-root tests of a column in time order: a report sheet."
);

/// The operation of time series analysis `test` and its options from `o`.
fn operation_of(test: StatTest, o: &StatOptions) -> OpResult<(&'static str, Json)> {
    let json = |v: serde_json::Result<Json>| v.map_err(|e| e.to_string());
    let (id, options) = match test {
        StatTest::Autocorrelation => (
            "timeseries.autocorrelation",
            json(serde_json::to_value(AutocorrelationOptions::from_stat(o)))?,
        ),
        StatTest::Arima => (
            "timeseries.arima",
            json(serde_json::to_value(ArimaOptions::from_stat(o)))?,
        ),
        StatTest::ExpSmoothing => (
            "timeseries.smoothing",
            json(serde_json::to_value(ExpSmoothingOptions::from_stat(o)))?,
        ),
        StatTest::Decomposition => (
            "timeseries.decomposition",
            json(serde_json::to_value(DecompositionOptions::from_stat(o)))?,
        ),
        StatTest::UnitRoot => (
            "timeseries.unit_root",
            json(serde_json::to_value(UnitRootOptions::from_stat(o)))?,
        ),
        other => return Err(format!("{} is not a time series analysis.", other.label())),
    };
    // Options are stored as JSON, which has no NaN or infinity (they become null).
    if let Json::Object(map) = &options
        && let Some((key, _)) = map.iter().find(|(_, v)| v.is_null())
    {
        let v = match key.as_str() {
            "alpha" => o.alpha,
            _ => o.conf_level,
        };
        return Err(format!("'{key}' must be a number, got '{v}'."));
    }
    Ok((id, options))
}

impl Session {
    /// The time series part of [`Session::run_test`]: runs the analysis of `spec` through its
    /// operation (report and data sheet, recorded), then adds `graphs` (computed by the
    /// caller; not recorded) in the same undo step. Returns the index of the report sheet.
    pub(crate) fn run_time_series(
        &mut self,
        spec: &TestSpec,
        graphs: Vec<GraphPlan>,
    ) -> OpResult<usize> {
        let StatInput::Columns(cols) = &spec.input else {
            return Err(format!(
                "The {} takes one column of values in time order, not indexed data.",
                spec.test.label()
            ));
        };
        let wb = self.workbook(spec.book)?;
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: cols
                .iter()
                .map(|&c| wb.columns[c].meta.short_name.clone())
                .collect(),
            x: None,
            range: None,
        };
        let (op, options) = operation_of(spec.test, &spec.options)?;
        let label = spec.test.label();
        self.group(label, |s| {
            let out = s.run_operation(op, inputs, options)?;
            s.finish_time_series(&out, graphs, label)
        })
    }

    /// Links the data sheet to the final report name and adds the model's graphs.
    pub(super) fn finish_time_series(
        &mut self,
        out: &super::OpOutcome,
        graphs: Vec<GraphPlan>,
        label: &str,
    ) -> OpResult<usize> {
        let report = out.sheets[0];
        let report_name = self.project.workbooks[report].name.clone();
        let data_name = match out.sheets.get(1) {
            Some(&d) => {
                let source = ("source".to_owned(), report_name.clone());
                if self.project.workbooks[d].metadata.first() != Some(&source) {
                    self.transact(label, None, |s| {
                        s.project.workbooks[d].metadata = vec![source];
                        Ok(())
                    })?;
                }
                self.project.workbooks[d].name.clone()
            }
            None => String::new(),
        };
        self.add_planned_graphs(&report_name, &data_name, graphs);
        self.active_book = Some(report);
        Ok(report)
    }
}
