//! Time series analyses of the Statistics menu (Statistics → Time series), built on
//! [`novaplot_analysis::stats::timeseries`]:
//!
//! - Autocorrelation: ACF and PACF with the white-noise band ±z/√n and the Ljung–Box test at
//!   every lag; a data sheet (`AutocorrelationData1`) and a two-panel stem graph.
//! - ARIMA(p,d,q)(P,D,Q)ₛ by CSS, ML or CSS-ML: coefficients with SE, z and p, σ², log
//!   likelihood, AIC, AICc and BIC, the forecasts with their prediction interval; a data sheet
//!   with the fitted values and residuals and the forecast, and a graph of the data and the
//!   forecast with the prediction band.
//! - Exponential smoothing (simple, Holt, damped Holt, Holt–Winters additive or multiplicative):
//!   the smoothing parameters and the forecast; a data sheet and a graph of the data, the
//!   one-step fitted values and the forecast.
//! - Decomposition (classical additive or multiplicative, or STL): the trend, seasonal and
//!   remainder components in a data sheet and a four-panel graph, with the strength of trend
//!   and seasonality (Hyndman & Athanasopoulos) computed here.
//! - Unit-root tests: augmented Dickey–Fuller and KPSS (report only).
//!
//! [`compute`] returns the report and the extras that [`Session::run_test`] adds in one undo
//! step. The report and data sheets are made by the operations `timeseries.<kind>`
//! (`operations/timeseries.rs`), so they are recorded and run again when the data change;
//! the graphs are added afterwards.
//!
//! # Input
//!
//! One column of values in time order, without gaps (masked or missing cells inside the
//! series are an error; trailing empty cells are ignored). The time axis of the graphs is the
//! X column of the sheet when it is evenly spaced, else the observation number; forecasts
//! continue it with the same step.
//!
//! [`Session::run_test`]: crate::Session::run_test

use novaplot_analysis::stats::Distribution;
use novaplot_analysis::stats::timeseries::{
    AcfOptions, AdfLags, ArimaMethod, ArimaOptions, BoxTestKind, DecomposeKind, Forecast,
    HoltWintersOptions, KpssLags, KpssNull, SeasonalOrder, SeasonalType, StlOptions, acf, adf_test,
    arima_with_progress, box_test, decompose, holt_winters, kpss_test, pacf, stl,
};
use novaplot_core::Color;
use novaplot_data::{Column, ColumnRole};
use novaplot_plot::{
    Dash, ErrorStyle, FillStyle, LegendPosition, LineStyle, Plot, PlotKind, ReferenceAxis,
    ReferenceLine,
};

use crate::fitting::fmt;
use crate::signal_ops::data_column;
use crate::stat_models::{Extra, GraphPlan, Model, Src};
use crate::stat_tests::{
    ReportTable, StatInput, StatOptions, StatReport, StatTest, name_of, numeric, p_text, se,
    verdict,
};
use crate::stats_ops::x_column;
use crate::{OpResult, Workbook};

/// Model of the exponential smoothing analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmoothingModel {
    /// Simple exponential smoothing (level only).
    Simple,
    /// Holt's linear trend.
    Holt,
    /// Holt's trend damped by φ.
    Damped,
    /// Holt–Winters with additive seasonality.
    #[default]
    Additive,
    /// Holt–Winters with multiplicative seasonality.
    Multiplicative,
}

/// Names of the smoothing models for [`StatOptions::set`] (`model`), in dialog order.
pub const SMOOTHING_MODELS: [(&str, SmoothingModel); 5] = [
    ("simple", SmoothingModel::Simple),
    ("holt", SmoothingModel::Holt),
    ("damped", SmoothingModel::Damped),
    ("additive", SmoothingModel::Additive),
    ("multiplicative", SmoothingModel::Multiplicative),
];

impl SmoothingModel {
    /// Name shown in the dialog and the report.
    pub fn label(self) -> &'static str {
        match self {
            SmoothingModel::Simple => "Simple exponential smoothing",
            SmoothingModel::Holt => "Holt (linear trend)",
            SmoothingModel::Damped => "Holt (damped trend)",
            SmoothingModel::Additive => "Holt–Winters additive",
            SmoothingModel::Multiplicative => "Holt–Winters multiplicative",
        }
    }

    /// Whether the model has a seasonal component (uses the period).
    pub fn seasonal(self) -> bool {
        matches!(
            self,
            SmoothingModel::Additive | SmoothingModel::Multiplicative
        )
    }
}

/// Method of the decomposition analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DecompositionMethod {
    /// Classical decomposition by moving averages, `x = T + S + R`.
    Additive,
    /// Classical decomposition, `x = T · S · R`.
    Multiplicative,
    /// STL (seasonal-trend decomposition by loess), periodic seasonal component.
    #[default]
    Stl,
}

/// Names of the decomposition methods for [`StatOptions::set`] (`decomposition`).
pub const DECOMPOSITIONS: [(&str, DecompositionMethod); 3] = [
    ("stl", DecompositionMethod::Stl),
    ("additive", DecompositionMethod::Additive),
    ("multiplicative", DecompositionMethod::Multiplicative),
];

impl DecompositionMethod {
    /// Name shown in the dialog and the report.
    pub fn label(self) -> &'static str {
        match self {
            DecompositionMethod::Additive => "Classical additive",
            DecompositionMethod::Multiplicative => "Classical multiplicative",
            DecompositionMethod::Stl => "STL (loess)",
        }
    }
}

/// Names of the ARIMA estimation methods for [`StatOptions::set`] (`estimation`).
pub const ARIMA_METHODS: [(&str, ArimaMethod); 3] = [
    ("css_ml", ArimaMethod::CssMl),
    ("ml", ArimaMethod::Ml),
    ("css", ArimaMethod::Css),
];

/// Name of an ARIMA estimation method in the dialog and the report.
pub fn arima_method_label(m: ArimaMethod) -> &'static str {
    match m {
        ArimaMethod::CssMl => "CSS, then exact ML",
        ArimaMethod::Ml => "Exact maximum likelihood",
        ArimaMethod::Css => "Conditional sum of squares",
    }
}

const BLUE: Color = Color::rgb(0x1f, 0x77, 0xb4);
const ORANGE: Color = Color::rgb(0xd5, 0x5e, 0x00);
const GREY: Color = Color::rgb(0x60, 0x60, 0x60);

/// Runs time series analysis `test` on `input` of `wb`; the time axis is X column `x`, else
/// the X column of the sheet.
pub(crate) fn compute(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    x: Option<usize>,
    o: &StatOptions,
) -> OpResult<Model> {
    compute_with_progress(wb, test, input, x, o, None)
}

/// Computes a time series model with optional optimiser progress.
pub(crate) fn compute_with_progress(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    x: Option<usize>,
    o: &StatOptions,
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<Model> {
    let ts = series(wb, test, input, x)?;
    match test {
        StatTest::Autocorrelation => acf_model(&ts, o),
        StatTest::Arima => arima_model(&ts, o, progress),
        StatTest::ExpSmoothing => smoothing_model(&ts, o),
        StatTest::Decomposition => decomposition_model(&ts, o),
        StatTest::UnitRoot => unit_root_model(&ts, o),
        other => Err(format!("{} is not a time series analysis.", other.label())),
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the data

/// A time series read from a sheet.
pub(crate) struct Series {
    /// Name of the column.
    pub name: String,
    /// The values.
    pub x: Vec<f64>,
    /// Time of each value (X column if evenly spaced, else 1, 2, …).
    pub t: Vec<f64>,
    /// Time step.
    pub dt: f64,
    /// Title of the time axis.
    pub t_title: String,
    /// Name of the time column (`Observation` without one).
    pub t_name: String,
    /// Unit of the time (empty without a time column).
    pub t_unit: String,
    /// Unit of the values.
    pub unit: String,
    /// The time column holds dates and times (`t` are seconds since 1970): result sheets
    /// get date/time columns again.
    pub datetime: bool,
}

impl Series {
    /// The `h` times after the end of the series.
    fn future(&self, h: usize) -> Vec<f64> {
        let last = self.t.last().copied().unwrap_or(0.0);
        (1..=h).map(|k| last + k as f64 * self.dt).collect()
    }
}

/// The one column of `input` as a gap-free series with its time axis (X column `time`,
/// else the sheet's).
fn series(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    time: Option<usize>,
) -> OpResult<Series> {
    let c = match input {
        StatInput::Columns(cols) if cols.len() == 1 => cols[0],
        StatInput::Columns(cols) => {
            return Err(format!(
                "The {} takes one column of values in time order, got {}.",
                test.label(),
                cols.len()
            ));
        }
        StatInput::Indexed { .. } => {
            return Err(format!(
                "The {} takes one column of values in time order, not indexed data.",
                test.label()
            ));
        }
    };
    let mut x = numeric(wb, c)?;
    let first = x.iter().position(|v| v.is_finite()).unwrap_or(0);
    let end = x.iter().rposition(|v| v.is_finite()).map_or(0, |i| i + 1);
    x.truncate(end);
    if let Some(i) = x[first..].iter().position(|v| !v.is_finite()) {
        return Err(format!(
            "Column {} has a missing or masked value in row {}; a time series needs a value at \
             every time (interpolate or fill the gap first).",
            name_of(wb, c),
            first + i + 1
        ));
    }
    let x = x.split_off(first);
    let n = x.len();
    let index = || {
        (
            (1..=n).map(|i| i as f64).collect::<Vec<_>>(),
            1.0,
            "Observation".to_owned(),
            String::new(),
        )
    };
    let mut datetime = false;
    let (t, dt, t_name, t_unit) = match time.or_else(|| x_column(wb, c)) {
        Some(xc) => {
            let col = &wb.columns[xc];
            let mut v = col.analysis_values();
            v.resize(first + n, f64::NAN);
            let v = v.split_off(first);
            let dt = if n > 1 {
                (v[n - 1] - v[0]) / (n - 1) as f64
            } else {
                1.0
            };
            let even = v.iter().all(|t| t.is_finite())
                && dt > 0.0
                && v.windows(2)
                    .all(|w| ((w[1] - w[0]) - dt).abs() <= 1e-6 * dt.abs());
            if even {
                let name = col.meta.display_name().to_owned();
                datetime = col.data_type() == novaplot_data::DataType::DateTime;
                (v, dt, name, col.meta.units.clone())
            } else {
                index()
            }
        }
        None => index(),
    };
    let t_title = match t_unit.as_str() {
        "" => t_name.clone(),
        u => format!("{t_name} ({u})"),
    };
    Ok(Series {
        name: name_of(wb, c),
        x,
        t,
        dt,
        t_title,
        t_name,
        t_unit,
        unit: wb.columns[c].meta.units.clone(),
        datetime,
    })
}

// ---------------------------------------------------------------------------------------------
// Helpers

/// Variance (population) of the finite values of `v`, NaN for fewer than two.
fn variance(v: &[f64]) -> f64 {
    let f: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if f.len() < 2 {
        return f64::NAN;
    }
    let m = f.iter().sum::<f64>() / f.len() as f64;
    f.iter().map(|x| (x - m).powi(2)).sum::<f64>() / f.len() as f64
}

/// A line plot of `y` against `x` of the data sheet.
fn line(x: &str, y: &str, name: &str, color: Color, width: f64) -> Plot {
    let mut p = Plot::new("", x, y, 0);
    p.name = name.into();
    p.line = LineStyle::solid(color, width);
    p
}

/// A stem (lollipop) plot of `y` against `x`.
fn stems(x: &str, y: &str, name: &str) -> Plot {
    let mut p = Plot::new("", x, y, 0).with_kind(PlotKind::Lollipop);
    p.name = name.into();
    p.line = LineStyle::solid(BLUE, 1.25);
    p.symbol.fill = BLUE;
    p.symbol.edge = BLUE;
    p.symbol.size = 4.0;
    p
}

/// A dashed reference line at `y` labelled `label`.
fn band_line(y: f64, label: &str) -> ReferenceLine {
    let mut r = ReferenceLine::at(ReferenceAxis::Y, y);
    r.label = label.into();
    r.line = LineStyle::solid(ORANGE, 1.0);
    r.line.dash = Dash::Dash;
    r
}

/// The forecast plot with its prediction band (error band of the half-width column).
fn forecast_plot(x: &str, y: &str, half: &str, level: f64, has_band: bool) -> Plot {
    let mut p = line(x, y, "Forecast", ORANGE, 1.5);
    if has_band {
        p.name = format!("Forecast ({} % interval)", fmt(100.0 * level));
        p.errors.visible = true;
        p.errors.y_column = half.into();
        p.errors.style = ErrorStyle::Band;
        p.errors.fill = FillStyle::solid(ORANGE.with_alpha(60));
        p.errors.line.visible = false;
    }
    p
}

/// The forecast table and the forecast columns (time, mean, lower, upper, half width).
fn forecast_table(ts: &Series, f: &Forecast) -> (ReportTable, [Vec<f64>; 5]) {
    let h = f.mean.len();
    let times = ts.future(h);
    let mut t = ReportTable::new("Forecast");
    t.num("Step", (1..=h).map(|k| k as f64));
    if ts.datetime {
        t.text(
            "Time",
            times
                .iter()
                .map(|s| novaplot_data::time::format_iso8601((s * 1e9).round() as i64)),
        );
    } else {
        t.num("Time", times.clone());
    }
    t.num("Forecast", f.mean.clone())
        .num("SE", f.se.clone())
        .num("Lower", f.lower.clone())
        .num("Upper", f.upper.clone());
    let half: Vec<f64> = f.upper.iter().zip(&f.mean).map(|(u, m)| u - m).collect();
    (
        t,
        [
            times,
            f.mean.clone(),
            f.lower.clone(),
            f.upper.clone(),
            half,
        ],
    )
}

/// The sheet columns from `(name, unit, role, comment, values)`.
fn sheet(cols: Vec<(&str, &str, ColumnRole, &str, Vec<f64>)>) -> Vec<Column> {
    cols.into_iter()
        .enumerate()
        .map(|(i, (name, unit, role, comment, v))| data_column(i, name, unit, role, comment, v))
        .collect()
}

/// As [`sheet`] for the results of series `ts`: if its time axis holds dates and times, the
/// time columns (its own name or "Forecast time", role X) become date/time columns again, so
/// tables and graphs show dates instead of seconds since 1970.
fn ts_sheet(ts: &Series, cols: Vec<(&str, &str, ColumnRole, &str, Vec<f64>)>) -> Vec<Column> {
    let mut columns = sheet(cols);
    if ts.datetime {
        for c in &mut columns {
            let is_time = c.meta.role == ColumnRole::X
                && (c.meta.long_name == ts.t_name || c.meta.long_name == "Forecast time");
            if is_time {
                let ns: Vec<i64> = c
                    .to_f64_vec()
                    .iter()
                    .map(|s| (s * 1e9).round() as i64)
                    .collect();
                *c = Column::from_datetime_ns(ns).with_meta(c.meta.clone());
            }
        }
    }
    columns
}

// ---------------------------------------------------------------------------------------------
// Autocorrelation

fn acf_model(ts: &Series, o: &StatOptions) -> OpResult<Model> {
    let opts = AcfOptions {
        max_lag: o.max_lag,
        level: o.conf_level,
    };
    let a = acf(&ts.x, &opts).map_err(se)?;
    let p = pacf(&ts.x, &opts).map_err(se)?;
    let m = a.acf.len() - 1;
    if m == 0 {
        return Err("The autocorrelation needs at least two values.".into());
    }
    let lags: Vec<f64> = (1..=m).map(|k| k as f64).collect();
    let boxes = (1..=m)
        .map(|k| box_test(&ts.x, k, 0, BoxTestKind::LjungBox, o.alpha).map_err(se))
        .collect::<OpResult<Vec<_>>>()?;
    let q: Vec<f64> = boxes.iter().map(|b| b.result.statistic).collect();
    let qp: Vec<f64> = boxes.iter().map(|b| b.result.p_value).collect();
    let mut table = ReportTable::new("Autocorrelation");
    table
        .num("Lag", lags.clone())
        .num("ACF", a.acf[1..].to_vec())
        .num("PACF", p.pacf.clone())
        .num("Ljung-Box Q", q.clone())
        .num("p-value", qp.clone());
    let last = &boxes[m - 1];
    let mut lb = ReportTable::new("Ljung-Box test");
    lb.text("Test", [format!("Ljung-Box, lags 1-{m}")])
        .num("Q", [last.result.statistic])
        .num("df", [last.df as f64])
        .num("p-value", [last.result.p_value]);
    let mut summary = ReportTable::new("Summary");
    let outside = a.acf[1..].iter().filter(|r| r.abs() > a.band).count();
    summary
        .text(
            "Quantity",
            ["N", "Largest lag", "Band ±z/√n", "Lags outside the band"].map(String::from),
        )
        .num("Value", [a.n as f64, m as f64, a.band, outside as f64]);
    let conclusion = verdict(
        o.alpha,
        last.result.p_value,
        &format!(
            "{} is autocorrelated (not white noise) up to lag {m}; {outside} of {m} autocorrelations lie outside ±{}",
            ts.name,
            p_text(a.band)
        ),
    );
    let lo = a.acf[1..]
        .iter()
        .chain(&p.pacf)
        .fold(-a.band, |m, &v| m.min(v));
    let columns = sheet(vec![
        ("Lag", "", ColumnRole::X, "Lag", lags),
        (
            "ACF",
            "",
            ColumnRole::Y,
            "Autocorrelation",
            a.acf[1..].to_vec(),
        ),
        ("PACF", "", ColumnRole::Y, "Partial autocorrelation", p.pacf),
        ("Ljung-Box Q", "", ColumnRole::Y, "Ljung-Box test", q),
        ("p-value", "", ColumnRole::Y, "Ljung-Box test", qp),
    ]);
    let level = fmt(100.0 * o.conf_level);
    let refs = || {
        vec![
            band_line(a.band, &format!("{level} %")),
            band_line(-a.band, ""),
            {
                let mut r = ReferenceLine::at(ReferenceAxis::Y, 0.0);
                r.line = LineStyle::solid(GREY, 0.75);
                r
            },
        ]
    };
    let range = Some(((lo * 1.15).min(-0.25), 1.0));
    let panel = GraphPlan {
        y_title: "PACF".into(),
        x_title: "Lag".into(),
        plots: vec![(Src::Data, stems("A", "C", "PACF"))],
        references: refs(),
        y_range: range,
        ..GraphPlan::default()
    };
    let graph = GraphPlan {
        title: format!("Autocorrelation of {}", ts.name),
        x_title: "Lag".into(),
        y_title: "ACF".into(),
        plots: vec![(Src::Data, stems("A", "B", "ACF"))],
        references: refs(),
        x_range: Some((0.0, m as f64 + 0.5)),
        y_range: range,
        panels: vec![panel],
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test: StatTest::Autocorrelation,
            tables: vec![table, lb, summary],
            conclusion,
        },
        extra: Extra {
            data: Some(("AutocorrelationData", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// ARIMA

/// `ARIMA(p,d,q)` or `ARIMA(p,d,q)(P,D,Q)[s]`.
fn arima_name(o: &StatOptions, seasonal: Option<SeasonalOrder>) -> String {
    let [p, d, q] = o.order;
    match seasonal {
        Some(s) => format!("ARIMA({p},{d},{q})({},{},{})[{}]", s.p, s.d, s.q, s.period),
        None => format!("ARIMA({p},{d},{q})"),
    }
}

fn arima_model(
    ts: &Series,
    o: &StatOptions,
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<Model> {
    let [p, d, q] = o.order;
    let seasonal = if o.seasonal.iter().any(|&k| k > 0) {
        if o.period < 2 {
            return Err("A seasonal ARIMA needs a period of at least 2.".into());
        }
        let [sp, sd, sq] = o.seasonal;
        Some(SeasonalOrder {
            p: sp,
            d: sd,
            q: sq,
            period: o.period,
        })
    } else {
        None
    };
    let mut opts = ArimaOptions::new(p, d, q);
    opts.seasonal = seasonal;
    opts.method = o.estimation;
    let fit = arima_with_progress(&ts.x, &opts, progress).map_err(se)?;
    let f = fit.forecast(o.horizon, o.conf_level).map_err(se)?;
    let name = arima_name(o, seasonal);
    let normal = Distribution::Normal { mean: 0.0, sd: 1.0 };
    let z: Vec<f64> = fit.coef.iter().zip(&fit.se).map(|(c, s)| c / s).collect();
    let pv: Vec<f64> = z.iter().map(|z| 2.0 * normal.sf(z.abs())).collect();
    let mut coef = ReportTable::new("Coefficients");
    coef.text("Term", fit.names.clone())
        .num("Estimate", fit.coef.clone())
        .num("SE", fit.se.clone())
        .num("z", z)
        .num("p-value", pv.clone());
    let mut model = ReportTable::new("Model");
    model
        .text(
            "Quantity",
            [
                "sigma^2",
                "Log likelihood",
                "AIC",
                "AICc",
                "BIC",
                "Observations used",
            ]
            .map(String::from),
        )
        .num(
            "Value",
            [
                fit.sigma2,
                fit.loglik,
                fit.aic,
                fit.aicc,
                fit.bic,
                fit.n_used as f64,
            ],
        );
    let (ftable, [ft, fm, flo, fhi, half]) = forecast_table(ts, &f);
    let fitted: Vec<f64> =
        ts.x.iter()
            .zip(&fit.residuals)
            .map(|(x, r)| x - r)
            .collect();
    let significant = fit
        .names
        .iter()
        .zip(&pv)
        .filter(|(_, p)| **p < o.alpha)
        .map(|(n, _)| n.as_str())
        .collect::<Vec<_>>();
    let conclusion = format!(
        "{name} of {} ({}): σ² = {}, AIC = {}. {} Forecast for {} steps with {} % prediction interval.",
        ts.name,
        arima_method_label(fit.method),
        fmt(fit.sigma2),
        fmt(fit.aic),
        if fit.on_boundary(1e-3) || (!pv.is_empty() && pv.iter().all(|p| !p.is_finite())) {
            // A degenerate fit (unit root, non-invertible MA, AR and MA terms cancelling): its
            // standard errors and tests mean nothing, so say so instead of "not significant".
            "The fit lies on the edge of the stationary/invertible region (a coefficient near ±1, \
             or AR and MA terms cancelling): standard errors and tests are not available. Try \
             fewer AR/MA terms or another order of differencing."
                .to_string()
        } else if significant.is_empty() {
            format!("No coefficient is significant at α = {}.", fmt(o.alpha))
        } else {
            format!(
                "Significant at α = {}: {}.",
                fmt(o.alpha),
                significant.join(", ")
            )
        },
        o.horizon,
        fmt(100.0 * o.conf_level)
    );
    let has_band = f.se.iter().any(|s| s.is_finite());
    let columns = ts_sheet(
        ts,
        vec![
            (&ts.t_name, &ts.t_unit, ColumnRole::X, "Data", ts.t.clone()),
            (&ts.name, &ts.unit, ColumnRole::Y, "Data", ts.x.clone()),
            ("Fitted", &ts.unit, ColumnRole::Y, &name, fitted),
            (
                "Residual",
                &ts.unit,
                ColumnRole::Y,
                &name,
                fit.residuals.clone(),
            ),
            ("Forecast time", &ts.t_unit, ColumnRole::X, "Forecast", ft),
            ("Forecast", &ts.unit, ColumnRole::Y, "Forecast", fm),
            ("Lower", &ts.unit, ColumnRole::Y, "Prediction interval", flo),
            ("Upper", &ts.unit, ColumnRole::Y, "Prediction interval", fhi),
            (
                "Half width",
                &ts.unit,
                ColumnRole::YErr,
                "Prediction interval",
                half,
            ),
        ],
    );
    let graph = GraphPlan {
        title: format!("{name} forecast of {}", ts.name),
        x_title: ts.t_title.clone(),
        y_title: ts.name.clone(),
        plots: vec![
            (Src::Data, line("A", "B", &ts.name, BLUE, 1.25)),
            (
                Src::Data,
                forecast_plot("E", "F", "I", o.conf_level, has_band),
            ),
        ],
        legend: Some(LegendPosition::default()),
        ..GraphPlan::default()
    };
    let resid = GraphPlan {
        title: format!("{name} residuals"),
        x_title: ts.t_title.clone(),
        y_title: "Residual".into(),
        plots: vec![(Src::Data, line("A", "D", "Residual", GREY, 1.0))],
        references: vec![ReferenceLine::at(ReferenceAxis::Y, 0.0)],
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test: StatTest::Arima,
            tables: vec![coef, model, ftable],
            conclusion,
        },
        extra: Extra {
            data: Some(("ArimaData", columns)),
            // The forecast last, so it is the graph shown after the run.
            graphs: vec![resid, graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Exponential smoothing

fn smoothing_model(ts: &Series, o: &StatOptions) -> OpResult<Model> {
    let model = o.smoothing;
    let opts = match model {
        SmoothingModel::Simple => HoltWintersOptions::simple(),
        SmoothingModel::Holt => HoltWintersOptions::holt(),
        SmoothingModel::Damped => HoltWintersOptions {
            damped: true,
            ..HoltWintersOptions::holt()
        },
        SmoothingModel::Additive => HoltWintersOptions::seasonal(SeasonalType::Additive, o.period),
        SmoothingModel::Multiplicative => {
            HoltWintersOptions::seasonal(SeasonalType::Multiplicative, o.period)
        }
    };
    let hw = holt_winters(&ts.x, &opts).map_err(se)?;
    let f = hw.forecast(o.horizon, o.conf_level).map_err(se)?;
    let used = ts.x.len() - hw.start;
    let rmse = (hw.sse / used as f64).sqrt();
    let mut params = ReportTable::new("Parameters");
    params
        .text(
            "Parameter",
            [
                "alpha (level)",
                "beta (trend)",
                "gamma (season)",
                "phi (damping)",
            ]
            .map(String::from),
        )
        .num("Value", [hw.alpha, hw.beta, hw.gamma, hw.phi]);
    let mut fit = ReportTable::new("Fit");
    fit.text(
        "Quantity",
        [
            "SSE",
            "RMSE (one-step)",
            "Start level",
            "Start trend",
            "Period",
            "Predicted values",
        ]
        .map(String::from),
    )
    .num(
        "Value",
        [
            hw.sse,
            rmse,
            hw.level0,
            hw.trend0,
            if model.seasonal() {
                o.period as f64
            } else {
                f64::NAN
            },
            used as f64,
        ],
    );
    let (ftable, [ft, fm, flo, fhi, half]) = forecast_table(ts, &f);
    let conclusion = format!(
        "{} of {}: α = {}{}; one-step RMSE {}. Forecast for {} steps.",
        model.label(),
        ts.name,
        fmt(hw.alpha),
        [("β", hw.beta), ("γ", hw.gamma), ("φ", hw.phi)]
            .iter()
            .filter(|(n, v)| v.is_finite() && !(*n == "φ" && *v == 1.0))
            .map(|(n, v)| format!(", {n} = {}", fmt(*v)))
            .collect::<String>(),
        fmt(rmse),
        o.horizon
    );
    let has_band = f.se.iter().any(|s| s.is_finite());
    let label = model.label();
    let columns = ts_sheet(
        ts,
        vec![
            (&ts.t_name, &ts.t_unit, ColumnRole::X, "Data", ts.t.clone()),
            (&ts.name, &ts.unit, ColumnRole::Y, "Data", ts.x.clone()),
            ("Fitted", &ts.unit, ColumnRole::Y, label, hw.fitted.clone()),
            ("Level", &ts.unit, ColumnRole::Y, label, hw.level.clone()),
            ("Forecast time", &ts.t_unit, ColumnRole::X, "Forecast", ft),
            ("Forecast", &ts.unit, ColumnRole::Y, "Forecast", fm),
            ("Lower", &ts.unit, ColumnRole::Y, "Prediction interval", flo),
            ("Upper", &ts.unit, ColumnRole::Y, "Prediction interval", fhi),
            (
                "Half width",
                &ts.unit,
                ColumnRole::YErr,
                "Prediction interval",
                half,
            ),
        ],
    );
    let mut fitted = line("A", "C", "Fitted (one step)", GREY, 1.0);
    fitted.line.dash = Dash::Dash;
    let graph = GraphPlan {
        title: format!("{label} of {}", ts.name),
        x_title: ts.t_title.clone(),
        y_title: ts.name.clone(),
        plots: vec![
            (Src::Data, line("A", "B", &ts.name, BLUE, 1.25)),
            (Src::Data, fitted),
            (
                Src::Data,
                forecast_plot("E", "F", "I", o.conf_level, has_band),
            ),
        ],
        legend: Some(LegendPosition::default()),
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test: StatTest::ExpSmoothing,
            tables: vec![params, fit, ftable],
            conclusion,
        },
        extra: Extra {
            data: Some(("SmoothingData", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Decomposition

/// Strength `max(0, 1 − Var(R) / Var(C + R))` of component `c` against remainder `r`
/// (Hyndman & Athanasopoulos, Forecasting: Principles and Practice, 3rd ed., §4.2).
pub(crate) fn strength(c: &[f64], r: &[f64]) -> f64 {
    let sum: Vec<f64> = c.iter().zip(r).map(|(a, b)| a + b).collect();
    let rem: Vec<f64> = c
        .iter()
        .zip(r)
        .map(|(a, b)| if a.is_finite() { *b } else { f64::NAN })
        .collect();
    (1.0 - variance(&rem) / variance(&sum)).max(0.0)
}

fn decomposition_model(ts: &Series, o: &StatOptions) -> OpResult<Model> {
    let method = o.decomposition;
    let period = o.period;
    let (trend, seasonal, remainder, figure) = match method {
        DecompositionMethod::Stl => {
            let r = stl(&ts.x, &StlOptions::new(period, None)).map_err(se)?;
            let figure = (0..period)
                .map(|k| {
                    let v: Vec<f64> = r.seasonal.iter().skip(k).step_by(period).copied().collect();
                    v.iter().sum::<f64>() / v.len() as f64
                })
                .collect();
            (r.trend, r.seasonal, r.remainder, figure)
        }
        _ => {
            let kind = if method == DecompositionMethod::Multiplicative {
                DecomposeKind::Multiplicative
            } else {
                DecomposeKind::Additive
            };
            let r = decompose(&ts.x, period, kind).map_err(se)?;
            (r.trend, r.seasonal, r.random, r.figure)
        }
    };
    let multiplicative = method == DecompositionMethod::Multiplicative;
    // Strengths on the log scale for the multiplicative model (log T + log S + log R).
    let tr = |v: &[f64]| -> Vec<f64> {
        if multiplicative {
            v.iter().map(|x| x.ln()).collect()
        } else {
            v.to_vec()
        }
    };
    let ft = strength(&tr(&trend), &tr(&remainder));
    let fs = strength(&tr(&seasonal), &tr(&remainder));
    let mut comps = ReportTable::new("Components");
    comps
        .text(
            "Component",
            ["Data", "Trend", "Seasonal", "Remainder"].map(String::from),
        )
        .num(
            "Variance",
            [
                variance(&ts.x),
                variance(&trend),
                variance(&seasonal),
                variance(&remainder),
            ],
        );
    let mut st = ReportTable::new("Strength");
    st.text(
        "Quantity",
        ["Trend strength", "Seasonal strength"].map(String::from),
    )
    .num("Value", [ft, fs]);
    let mut fig = ReportTable::new("Seasonal figure");
    fig.num("Season", (1..=period).map(|k| k as f64))
        .num("Effect", figure);
    let conclusion = format!(
        "{} decomposition of {} with period {period}: trend strength {}, seasonal strength {} (0 = none, 1 = the component dominates the remainder).",
        method.label(),
        ts.name,
        fmt((ft * 1000.0).round() / 1000.0),
        fmt((fs * 1000.0).round() / 1000.0),
    );
    let label = method.label();
    // Multiplicative seasonal and remainder components are factors.
    let factor = if multiplicative { "" } else { &ts.unit };
    let columns = ts_sheet(
        ts,
        vec![
            (&ts.t_name, &ts.t_unit, ColumnRole::X, "Data", ts.t.clone()),
            (&ts.name, &ts.unit, ColumnRole::Y, "Data", ts.x.clone()),
            ("Trend", &ts.unit, ColumnRole::Y, label, trend),
            ("Seasonal", factor, ColumnRole::Y, label, seasonal),
            ("Remainder", factor, ColumnRole::Y, label, remainder),
        ],
    );
    let panel = |y: &str, title: &str, color: Color| GraphPlan {
        x_title: ts.t_title.clone(),
        y_title: title.into(),
        plots: vec![(Src::Data, line("A", y, title, color, 1.0))],
        ..GraphPlan::default()
    };
    let mut graph = panel("B", &ts.name, BLUE);
    // A short title like those of the other panels: a long series name does not fit beside a
    // short panel and ran into the next one. The name stays on the plot and the graph title.
    graph.y_title = "Data".into();
    graph.title = format!("{label} decomposition of {}", ts.name);
    graph.panels = vec![
        panel("C", "Trend", ORANGE),
        panel("D", "Seasonal", Color::rgb(0x2c, 0xa0, 0x2c)),
        {
            let mut p = panel("E", "Remainder", GREY);
            p.references = vec![ReferenceLine::at(
                ReferenceAxis::Y,
                if multiplicative { 1.0 } else { 0.0 },
            )];
            p
        },
    ];
    Ok(Model {
        report: StatReport {
            test: StatTest::Decomposition,
            tables: vec![comps, st, fig],
            conclusion,
        },
        extra: Extra {
            data: Some(("DecompositionData", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Unit-root tests

fn unit_root_model(ts: &Series, o: &StatOptions) -> OpResult<Model> {
    let adf = adf_test(&ts.x, AdfLags::Default).map_err(se)?;
    let kpss = kpss_test(&ts.x, o.kpss_null, KpssLags::Short).map_err(se)?;
    let stationarity = match o.kpss_null {
        KpssNull::Level => "level stationary",
        KpssNull::Trend => "trend stationary",
    };
    let note = |outside: bool| {
        if outside {
            "p beyond the table".to_owned()
        } else {
            "interpolated".to_owned()
        }
    };
    let mut t = ReportTable::new("Unit-root tests");
    t.text(
        "Test",
        ["Augmented Dickey-Fuller", "KPSS"].map(String::from),
    )
    .text(
        "Null hypothesis",
        [
            "unit root (not stationary)".to_owned(),
            stationarity.to_owned(),
        ],
    )
    .num("Statistic", [adf.statistic, kpss.statistic])
    .num("Lags", [adf.lags as f64, kpss.lags as f64])
    .num("p-value", [adf.p_value, kpss.p_value])
    .text(
        "p-value from",
        [note(adf.p_outside_table), note(kpss.p_outside_table)],
    );
    let a = o.alpha;
    let adf_rejects = adf.p_value < a;
    let kpss_rejects = kpss.p_value < a;
    let reading = match (adf_rejects, kpss_rejects) {
        (true, false) => format!(
            "{} looks stationary: ADF rejects a unit root and KPSS does not reject {stationarity}.",
            ts.name
        ),
        (false, true) => format!(
            "{} looks non-stationary (unit root): ADF does not reject a unit root and KPSS rejects {stationarity}; difference the series.",
            ts.name
        ),
        (true, true) => format!(
            "The tests disagree for {}: both reject their null hypothesis (possibly a trend or a structural break).",
            ts.name
        ),
        (false, false) => format!(
            "The tests are inconclusive for {}: neither rejects its null hypothesis (too few data?).",
            ts.name
        ),
    };
    let conclusion = format!(
        "{reading} At α = {}: ADF p = {}, KPSS p = {}.",
        fmt(a),
        p_text(adf.p_value),
        p_text(kpss.p_value)
    );
    Ok(Model::report_only(StatReport {
        test: StatTest::UnitRoot,
        tables: vec![t],
        conclusion,
    }))
}
