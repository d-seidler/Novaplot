//! Control charts and process capability of the Statistics menu (STA-14), built on
//! [`novaplot_analysis::stats::spc`].
//!
//! [`compute`] turns the library result into the report that the `quality.<chart>` operation
//! (`operations/quality.rs`) writes as the report sheet (`ControlChart1`, `Capability1`) and
//! an [`Extra`] with a data sheet (`ControlChartData1`, `CapabilityData1`) and the graph, which
//! [`Session::run_test`] adds after the operation, all in one undo step:
//!
//! - Control charts (X̄–R, X̄–S, I-MR, p, np, c, u): the statistic as line and symbols, the
//!   centre line and the control limits as step lines (each point's values over its width,
//!   so limits that vary from point to point show), the points that violate a run rule in
//!   red; X̄–R, X̄–S and I-MR get a second panel below with the R, S or MR chart.
//! - Capability: a density histogram with the normal curves of the within and the overall
//!   sigma and vertical lines at LSL, target and USL.
//!
//! Every line of the graph is drawn from a column of the data sheet (none is a fixed
//! reference line and no axis range is fixed), so the graph follows the results when the
//! operation runs again with other options.
//!
//! # Input
//!
//! - X̄–R, X̄–S, capability: one column cut into consecutive subgroups of the subgroup size
//!   (an incomplete last subgroup is left out), one column per subgroup, or indexed data (a
//!   value column and a subgroup id column). Capability with subgroup size 1 uses the
//!   individuals and the moving-range sigma.
//! - I-MR: one column of individual values in time order.
//! - p, u: the counts column, then the sample-size column; np: the counts and optionally the
//!   (constant) sample sizes, else the subgroup size; c: the counts column.
//!
//! Missing and masked cells are skipped.
//!
//! [`Session::run_test`]: crate::Session::run_test

use novaplot_analysis::stats::Distribution;
use novaplot_analysis::stats::spc::{
    self, AttributeBaseline, AttributeOptions, Baseline, ChartOptions, ControlChart, NELSON,
    RunRule, SpecLimits, WESTERN_ELECTRIC,
};
use novaplot_core::Color;
use novaplot_data::{Column, ColumnRole};
use novaplot_plot::{Dash, HistNorm, LegendPosition, LineStyle, Plot, PlotKind, SymbolShape};

use crate::fitting::fmt;
use crate::signal_ops::data_column;
use crate::stat_models::{Extra, GraphPlan, Model, Src};
use crate::stat_tests::{
    ReportTable, StatInput, StatOptions, StatReport, StatTest, factor, name_of, numeric, se,
};
use crate::{OpResult, Workbook};

/// The run (sensitizing) rules a control chart is checked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunRules {
    /// Only points beyond the control limits.
    None,
    /// Western Electric rules 1–4.
    #[default]
    WesternElectric,
    /// Nelson rules 1–8.
    Nelson,
}

/// Names of the run rule sets for [`StatOptions::set`] (`rules`), in dialog order.
pub const RUN_RULES: [(&str, RunRules); 3] = [
    ("none", RunRules::None),
    ("western_electric", RunRules::WesternElectric),
    ("nelson", RunRules::Nelson),
];

impl RunRules {
    /// Name shown in the dialog and the report.
    pub fn label(self) -> &'static str {
        match self {
            RunRules::None => "Limits only",
            RunRules::WesternElectric => "Western Electric",
            RunRules::Nelson => "Nelson",
        }
    }

    /// The rules with their report labels (`WE2: 2 of 3 beyond 2σ`).
    fn rules(self) -> Vec<(String, RunRule)> {
        let (prefix, rules): (&str, &[RunRule]) = match self {
            RunRules::None => return Vec::new(),
            RunRules::WesternElectric => ("WE", &WESTERN_ELECTRIC),
            RunRules::Nelson => ("N", &NELSON),
        };
        rules
            .iter()
            .enumerate()
            .map(|(k, &r)| (format!("{prefix}{}: {}", k + 1, rule_text(r)), r))
            .collect()
    }
}

/// What rule `r` checks, in words.
fn rule_text(r: RunRule) -> String {
    match r {
        RunRule::Beyond3Sigma => "1 point beyond 3σ".into(),
        RunRule::TwoOfThreeBeyond2Sigma => "2 of 3 beyond 2σ".into(),
        RunRule::FourOfFiveBeyond1Sigma => "4 of 5 beyond 1σ".into(),
        RunRule::SameSide(n) => format!("{n} in a row on one side"),
        RunRule::Trend(n) => format!("{n} in a row rising or falling"),
        RunRule::Alternating(n) => format!("{n} in a row alternating"),
        RunRule::WithinOneSigma(n) => format!("{n} in a row within 1σ"),
        RunRule::BeyondOneSigma(n) => format!("{n} in a row beyond 1σ"),
    }
}

/// Label of a point beyond the limits when no run rules are checked.
const BEYOND: &str = "Beyond limits";

const RED: Color = Color::rgb(0xd6, 0x27, 0x28);
const GREEN: Color = Color::rgb(0x2c, 0xa0, 0x2c);
const ORANGE: Color = Color::rgb(0xd5, 0x5e, 0x00);

/// Runs control chart or capability analysis `test` on `input` of `wb`.
pub(crate) fn compute(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    o: &StatOptions,
) -> OpResult<Model> {
    use StatTest::*;
    match test {
        XbarR | XbarS | IndividualsMr => variables_model(wb, test, input, o),
        PChart | NpChart | CChart | UChart => attributes_model(wb, test, input, o),
        Capability => capability_model(wb, input, o),
        other => Err(format!("{} is not a quality analysis.", other.label())),
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the data

/// The finite values of column `c`.
fn finite(wb: &Workbook, c: usize) -> OpResult<Vec<f64>> {
    Ok(numeric(wb, c)?
        .into_iter()
        .filter(|v| v.is_finite())
        .collect())
}

/// Subgroups of `input` (see the module docs) and the number of values left out of an
/// incomplete last subgroup.
fn subgroups(wb: &Workbook, input: &StatInput, size: usize) -> OpResult<(Vec<Vec<f64>>, usize)> {
    match input {
        StatInput::Columns(cols) => match cols.as_slice() {
            [] => Err("Select the data column(s) first.".into()),
            [c] => {
                if size < 2 {
                    return Err("Subgroups need a subgroup size of at least 2.".into());
                }
                let v = finite(wb, *c)?;
                let groups: Vec<Vec<f64>> = v.chunks_exact(size).map(<[f64]>::to_vec).collect();
                if groups.is_empty() {
                    return Err(format!(
                        "Column {} has {} values, fewer than one subgroup of {size}.",
                        name_of(wb, *c),
                        v.len()
                    ));
                }
                Ok((groups, v.len() % size))
            }
            cols => Ok((
                cols.iter()
                    .map(|&c| finite(wb, c))
                    .collect::<OpResult<_>>()?,
                0,
            )),
        },
        StatInput::Indexed { values, groups } => {
            let [g] = groups.as_slice() else {
                return Err(format!(
                    "Indexed data needs one subgroup id column, got {}.",
                    groups.len()
                ));
            };
            if g == values {
                return Err("The value column and the subgroup column must differ.".into());
            }
            let v = numeric(wb, *values)?;
            let (_, levels) = factor(wb, *g)?;
            let k = levels.iter().flatten().map(|l| l.0 + 1).max().unwrap_or(0);
            let mut out = vec![Vec::new(); k];
            for (i, l) in levels.iter().enumerate() {
                if let (Some(l), Some(&x)) = (l, v.get(i))
                    && x.is_finite()
                {
                    out[l.0].push(x);
                }
            }
            out.retain(|g| !g.is_empty());
            Ok((out, 0))
        }
    }
}

/// The one column of an analysis that takes a single column.
fn single(wb: &Workbook, test: StatTest, input: &StatInput) -> OpResult<Vec<f64>> {
    match input {
        StatInput::Columns(cols) if cols.len() == 1 => finite(wb, cols[0]),
        StatInput::Columns(cols) => Err(format!(
            "The {} takes one column, got {}.",
            test.label(),
            cols.len()
        )),
        StatInput::Indexed { .. } => Err(format!(
            "The {} takes one column of values in time order, not indexed data.",
            test.label()
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// Control charts

/// One panel of a control chart.
struct Panel {
    /// Name in the report (`Xbar`, `R`, `p`).
    name: &'static str,
    /// Y axis title.
    title: &'static str,
    chart: ControlChart,
    /// Signals: (point index, rule label), by point.
    signals: Vec<(usize, String)>,
}

/// The signals of `chart`: points beyond the limits, or the points where a rule of `rules`
/// fires.
fn signals(chart: &ControlChart, rules: RunRules) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = match rules {
        RunRules::None => chart
            .beyond_limits()
            .into_iter()
            .map(|i| (i, BEYOND.to_owned()))
            .collect(),
        _ => {
            let z = chart.z_scores();
            rules
                .rules()
                .into_iter()
                .flat_map(|(label, r)| {
                    spc::run_rule(&z, r)
                        .into_iter()
                        .map(move |i| (i, label.clone()))
                })
                .collect()
        }
    };
    out.sort_by_key(|s| s.0);
    out
}

/// The value of `v` if it is the same at every finite point, else NaN.
fn constant(v: &[f64]) -> f64 {
    let mut it = v.iter().copied().filter(|x| x.is_finite());
    let Some(first) = it.next() else {
        return f64::NAN;
    };
    if it.all(|x| (x - first).abs() <= 1e-12 * first.abs().max(1.0)) {
        first
    } else {
        f64::NAN
    }
}

/// Baseline of a variables chart from the options.
fn baseline(o: &StatOptions) -> OpResult<Baseline> {
    Ok(match (o.process_mean, o.sigma) {
        (Some(mean), Some(sigma)) => Baseline::Given { mean, sigma },
        (None, None) if o.phase_one > 0 => Baseline::PhaseOne(o.phase_one),
        (None, None) => Baseline::All,
        _ => {
            return Err(
                "Give both the process mean and sigma, or neither (to estimate them).".into(),
            );
        }
    })
}

fn variables_model(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    o: &StatOptions,
) -> OpResult<Model> {
    let opts = ChartOptions {
        baseline: baseline(o)?,
        ..ChartOptions::default()
    };
    let mut notes = Vec::new();
    let (chart, sizes) = if test == StatTest::IndividualsMr {
        let v = single(wb, test, input)?;
        let n = v.len();
        (spc::individuals_mr(&v, &opts).map_err(se)?, vec![1; n])
    } else {
        let (groups, dropped) = subgroups(wb, input, o.subgroup_size)?;
        if dropped > 0 {
            notes.push(format!(
                "The last {dropped} value(s) do not fill a subgroup and are left out."
            ));
        }
        let sizes = groups.iter().map(Vec::len).collect();
        let c = if test == StatTest::XbarR {
            spc::xbar_r(&groups, &opts)
        } else {
            spc::xbar_s(&groups, &opts)
        };
        (c.map_err(se)?, sizes)
    };
    let (loc, disp, x_title) = match test {
        StatTest::XbarR => (("Xbar", "Subgroup mean X̄"), ("R", "Range R"), "Subgroup"),
        StatTest::XbarS => (
            ("Xbar", "Subgroup mean X̄"),
            ("S", "Standard deviation S"),
            "Subgroup",
        ),
        _ => (
            ("I", "Individual value"),
            ("MR", "Moving range MR"),
            "Observation",
        ),
    };
    let location = Panel {
        name: loc.0,
        title: loc.1,
        signals: signals(&chart.location, o.rules),
        chart: chart.location,
    };
    let dispersion = Panel {
        name: disp.0,
        title: disp.1,
        signals: signals(&chart.dispersion, RunRules::None),
        chart: chart.dispersion,
    };
    let size = constant(&sizes.iter().map(|&n| n as f64).collect::<Vec<_>>());
    let mut est = ReportTable::new("Estimates");
    let phase = match opts.baseline {
        Baseline::All => "all points".to_owned(),
        Baseline::PhaseOne(k) => format!("first {k} points (phase I)"),
        Baseline::Given { .. } => "given mean and sigma".to_owned(),
    };
    est.text(
        "Quantity",
        [
            "Process mean",
            "Sigma (within)",
            "Points",
            "Subgroup size",
            "Limits from",
        ]
        .map(String::from),
    )
    .text(
        "Value",
        [
            fmt(chart.mean),
            fmt(chart.sigma),
            location.chart.statistic.len().to_string(),
            if size.is_finite() {
                fmt(size)
            } else {
                "varies".into()
            },
            phase,
        ],
    );
    chart_model(
        test,
        x_title,
        vec![location, dispersion],
        est,
        o.rules,
        notes,
    )
}

fn attributes_model(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    o: &StatOptions,
) -> OpResult<Model> {
    let StatInput::Columns(cols) = input else {
        return Err(format!(
            "The {} takes columns (counts, then sample sizes), not indexed data.",
            test.label()
        ));
    };
    let wants_sizes = matches!(test, StatTest::PChart | StatTest::UChart);
    let (counts, sizes) = match (cols.as_slice(), test) {
        ([c], StatTest::CChart | StatTest::NpChart) => (finite(wb, *c)?, None),
        ([c, n], _) if test != StatTest::CChart => {
            let (c, n) = (numeric(wb, *c)?, numeric(wb, *n)?);
            let (c, n): (Vec<f64>, Vec<f64>) = c
                .iter()
                .zip(&n)
                .filter(|(a, b)| a.is_finite() && b.is_finite())
                .map(|(a, b)| (*a, *b))
                .unzip();
            (c, Some(n))
        }
        _ => {
            return Err(format!(
                "The {} takes {}, got {} column(s).",
                test.label(),
                if wants_sizes {
                    "the counts column, then the sample-size column"
                } else if test == StatTest::NpChart {
                    "the counts column and optionally the sample-size column"
                } else {
                    "one column of defect counts"
                },
                cols.len()
            ));
        }
    };
    let opts = AttributeOptions {
        baseline: match o.process_mean {
            Some(v) => AttributeBaseline::Given(v),
            None if o.phase_one > 0 => AttributeBaseline::PhaseOne(o.phase_one),
            None => AttributeBaseline::All,
        },
        ..AttributeOptions::default()
    };
    let (chart, panel, size_text) = match test {
        StatTest::PChart => (
            spc::p_chart(&counts, sizes.as_deref().unwrap_or_default(), &opts),
            ("p", "Proportion defective p"),
            sizes.as_deref().map_or(f64::NAN, constant),
        ),
        StatTest::UChart => (
            spc::u_chart(&counts, sizes.as_deref().unwrap_or_default(), &opts),
            ("u", "Defects per unit u"),
            sizes.as_deref().map_or(f64::NAN, constant),
        ),
        StatTest::NpChart => {
            let n = match &sizes {
                Some(s) => {
                    let n = constant(s);
                    if !n.is_finite() {
                        return Err("The np chart needs a constant sample size; use the p chart for varying sizes.".into());
                    }
                    n
                }
                None => o.subgroup_size as f64,
            };
            let opts = AttributeOptions {
                baseline: match opts.baseline {
                    AttributeBaseline::Given(np) => AttributeBaseline::Given(np / n),
                    b => b,
                },
                ..opts
            };
            (
                spc::np_chart(&counts, n, &opts),
                ("np", "Number defective np"),
                n,
            )
        }
        _ => (spc::c_chart(&counts, &opts), ("c", "Defects c"), 1.0),
    };
    let chart = chart.map_err(se)?;
    let mut est = ReportTable::new("Estimates");
    let phase = match opts.baseline {
        AttributeBaseline::All => "all points".to_owned(),
        AttributeBaseline::PhaseOne(k) => format!("first {k} points (phase I)"),
        AttributeBaseline::Given(_) => "given centre line".to_owned(),
    };
    est.text(
        "Quantity",
        ["Centre line", "Points", "Sample size", "Limits from"].map(String::from),
    )
    .text(
        "Value",
        [
            fmt(constant(&chart.center)),
            chart.statistic.len().to_string(),
            if size_text.is_finite() {
                fmt(size_text)
            } else {
                "varies".into()
            },
            phase,
        ],
    );
    let panel = Panel {
        name: panel.0,
        title: panel.1,
        signals: signals(&chart, o.rules),
        chart,
    };
    chart_model(test, "Sample", vec![panel], est, o.rules, Vec::new())
}

/// The report, data sheet and graph of a control chart with `panels` (location first).
fn chart_model(
    test: StatTest,
    x_title: &str,
    panels: Vec<Panel>,
    estimates: ReportTable,
    rules: RunRules,
    notes: Vec<String>,
) -> OpResult<Model> {
    let m = panels[0].chart.statistic.len();
    let mut limits = ReportTable::new("Control limits");
    limits
        .text("Chart", panels.iter().map(|p| p.name.to_owned()))
        .num("Centre", panels.iter().map(|p| constant(&p.chart.center)))
        .num("LCL", panels.iter().map(|p| constant(&p.chart.lcl)))
        .num("UCL", panels.iter().map(|p| constant(&p.chart.ucl)))
        .text(
            "Limits",
            panels.iter().map(|p| {
                if constant(&p.chart.ucl).is_nan() {
                    "per point (data sheet)".to_owned()
                } else {
                    "constant".to_owned()
                }
            }),
        )
        .num("Signals", panels.iter().map(|p| p.signals.len() as f64));
    let mut viol = ReportTable::new("Violations");
    let rows: Vec<(&Panel, &(usize, String))> = panels
        .iter()
        .flat_map(|p| p.signals.iter().map(move |s| (p, s)))
        .collect();
    viol.text("Chart", rows.iter().map(|(p, _)| p.name.to_owned()))
        .num("Point", rows.iter().map(|(_, s)| (s.0 + 1) as f64))
        .num("Value", rows.iter().map(|(p, s)| p.chart.statistic[s.0]))
        .text("Rule", rows.iter().map(|(_, s)| s.1.clone()));

    // Conclusion: the points of every chart with signals and the rules they break.
    let parts: Vec<String> = panels
        .iter()
        .filter(|p| !p.signals.is_empty())
        .map(|p| {
            let mut points: Vec<usize> = p.signals.iter().map(|s| s.0 + 1).collect();
            points.dedup();
            let mut codes: Vec<&str> = p
                .signals
                .iter()
                .map(|s| s.1.split(':').next().unwrap_or(""))
                .collect();
            codes.sort_unstable();
            codes.dedup();
            format!(
                "{} chart point{} {} ({})",
                p.name,
                if points.len() == 1 { "" } else { "s" },
                points
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                codes.join(", ")
            )
        })
        .collect();
    let rule_set = match rules {
        RunRules::None => "the control limits".to_owned(),
        r => format!("the limits and the {} rules", r.label()),
    };
    let mut conclusion = if parts.is_empty() {
        format!("In statistical control: no point violates {rule_set}.")
    } else {
        format!(
            "Not in statistical control ({rule_set}): {}.",
            parts.join("; ")
        )
    };
    for n in notes {
        conclusion.push(' ');
        conclusion.push_str(&n);
    }

    // Data sheet: point number, then per panel statistic, centre, limits and signals; then
    // the step lines of the centre and the limits (each point's values over its width). The
    // graph draws the centre line and the limits from these columns, so they follow the
    // results when the analysis runs again with other options.
    let mut columns: Vec<Column> = Vec::new();
    let mut push = |name: &str, role: ColumnRole, comment: &str, values: Vec<f64>| {
        let i = columns.len();
        columns.push(data_column(i, name, "", role, comment, values));
        novaplot_io::csv::short_name(i)
    };
    let point = push(
        x_title,
        ColumnRole::X,
        "Point number",
        (1..=m).map(|i| i as f64).collect(),
    );
    let mut panel_columns = Vec::new();
    for p in &panels {
        let c = &p.chart;
        let comment = format!("{} chart", p.name);
        let stat = push(p.name, ColumnRole::Y, &comment, c.statistic.clone());
        push("Centre", ColumnRole::Y, &comment, c.center.clone());
        push("LCL", ColumnRole::Y, &comment, c.lcl.clone());
        push("UCL", ColumnRole::Y, &comment, c.ucl.clone());
        let mut flagged = vec![f64::NAN; m];
        for s in &p.signals {
            flagged[s.0] = c.statistic[s.0];
        }
        let sig = push("Signal", ColumnRole::Y, &comment, flagged);
        panel_columns.push((stat, sig));
    }
    let step_x = push(
        "Step X",
        ColumnRole::X,
        "Step lines",
        (0..m)
            .flat_map(|i| [i as f64 + 0.5, i as f64 + 1.5])
            .collect(),
    );
    let step = |v: &[f64]| v.iter().flat_map(|&y| [y, y]).collect::<Vec<f64>>();
    let limit_line = || {
        let mut l = LineStyle::solid(RED, 1.0);
        l.dash = Dash::Dash;
        l
    };
    let mut plans = Vec::new();
    for (p, (stat, sig)) in panels.iter().zip(panel_columns) {
        let c = &p.chart;
        let comment = format!("{} chart", p.name);
        let centre = push("Step Centre", ColumnRole::Y, &comment, step(&c.center));
        let lcl = push("Step LCL", ColumnRole::Y, &comment, step(&c.lcl));
        let ucl = push("Step UCL", ColumnRole::Y, &comment, step(&c.ucl));

        let mut line = Plot::new("", &point, &stat, 0).with_kind(PlotKind::LineSymbol);
        line.name = p.title.into();
        line.line.width = 1.0;
        line.symbol.size = 4.0;
        let mut red = Plot::new("", &point, &sig, 0).with_kind(PlotKind::Scatter);
        red.name = "Signals".into();
        red.symbol.fill = RED;
        red.symbol.edge = RED;
        red.symbol.size = 7.0;
        red.symbol.shape = SymbolShape::Circle;
        red.in_legend = false;
        let mut plots = vec![(Src::Data, line), (Src::Data, red)];
        for (name, y, style) in [
            ("Centre line", &centre, LineStyle::solid(GREEN, 1.0)),
            ("UCL", &ucl, limit_line()),
            ("LCL", &lcl, limit_line()),
        ] {
            let mut s = Plot::new("", &step_x, y, 0);
            s.name = name.into();
            s.line = style;
            s.in_legend = false;
            plots.push((Src::Data, s));
        }
        // No fixed axis ranges: the axes follow the data when the analysis runs again.
        plans.push(GraphPlan {
            x_title: x_title.into(),
            y_title: p.title.into(),
            plots,
            ..GraphPlan::default()
        });
    }
    let mut plans = plans.into_iter();
    let mut graph = plans.next().expect("one panel");
    graph.title = test.label().into();
    graph.panels = plans.collect();
    Ok(Model {
        report: StatReport {
            test,
            tables: vec![limits, estimates, viol],
            conclusion,
        },
        extra: Extra {
            data: Some(("ControlChartData", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Capability

/// Expected fraction below `lsl` and above `usl` of a normal distribution (NaN without the
/// limit).
fn expected(mean: f64, sd: f64, lsl: Option<f64>, usl: Option<f64>) -> (f64, f64) {
    let d = Distribution::Normal { mean, sd };
    (
        lsl.map_or(f64::NAN, |l| d.cdf(l)),
        usl.map_or(f64::NAN, |u| d.sf(u)),
    )
}

/// `a + b`, treating NaN as 0 unless both are NaN.
fn total(a: f64, b: f64) -> f64 {
    if a.is_nan() && b.is_nan() {
        f64::NAN
    } else {
        a.max(0.0) + b.max(0.0)
    }
}

fn capability_model(wb: &Workbook, input: &StatInput, o: &StatOptions) -> OpResult<Model> {
    let single_column = matches!(input, StatInput::Columns(c) if c.len() == 1);
    let (values, sigma, method, size) = if o.subgroup_size == 1 && single_column {
        let v = single(wb, StatTest::Capability, input)?;
        let c = spc::individuals_mr(&v, &ChartOptions::default()).map_err(se)?;
        (v, c.sigma, "MR̄/d2 (moving range of 2)", 1.0)
    } else {
        let (groups, _) = subgroups(wb, input, o.subgroup_size)?;
        let sizes: Vec<f64> = groups.iter().map(|g| g.len() as f64).collect();
        let size = constant(&sizes);
        let opts = ChartOptions::default();
        let (c, method) = if size.is_finite() {
            (spc::xbar_r(&groups, &opts), "R̄/d2 (subgroup ranges)")
        } else {
            (
                spc::xbar_s(&groups, &opts),
                "pooled S/c4 (unequal subgroups)",
            )
        };
        let sigma = c.map_err(se)?.sigma;
        (groups.concat(), sigma, method, size)
    };
    let spec = SpecLimits {
        lsl: o.lsl,
        usl: o.usl,
        target: o.target,
    };
    let cap = spc::capability(&values, sigma, &spec, o.conf_level).map_err(se)?;
    let nan = f64::NAN;
    let mut idx = ReportTable::new("Capability indices");
    idx.text(
        "Index",
        ["Cp", "Cpk", "Cpl", "Cpu", "Pp", "Ppk", "Ppl", "Ppu", "Cpm"].map(String::from),
    )
    .num(
        "Value",
        [
            cap.cp, cap.cpk, cap.cpl, cap.cpu, cap.pp, cap.ppk, cap.ppl, cap.ppu, cap.cpm,
        ],
    )
    .num(
        "Lower CL",
        [cap.cp_ci.0, cap.cpk_ci.0, nan, nan, nan, nan, nan, nan, nan],
    )
    .num(
        "Upper CL",
        [cap.cp_ci.1, cap.cpk_ci.1, nan, nan, nan, nan, nan, nan, nan],
    );
    let mut data = ReportTable::new("Process data");
    data.text(
        "Quantity",
        [
            "N",
            "Mean",
            "Sigma (within)",
            "Sigma (overall)",
            "LSL",
            "USL",
            "Target",
            "Subgroup size",
        ]
        .map(String::from),
    )
    .num(
        "Value",
        [
            cap.n as f64,
            cap.mean,
            cap.sigma_within,
            cap.sigma_overall,
            o.lsl.unwrap_or(nan),
            o.usl.unwrap_or(nan),
            cap.target,
            size,
        ],
    )
    .text(
        "Note",
        ["", "", method, "sample SD (n − 1)", "", "", "", ""].map(String::from),
    );
    let n = values.len() as f64;
    let obs = |f: &dyn Fn(f64) -> bool, limit: Option<f64>| {
        limit.map_or(nan, |_| {
            values.iter().filter(|&&v| f(v)).count() as f64 / n * 1e6
        })
    };
    let below = obs(&|v| o.lsl.is_some_and(|l| v < l), o.lsl);
    let above = obs(&|v| o.usl.is_some_and(|u| v > u), o.usl);
    let (wl, wu) = expected(cap.mean, cap.sigma_within, o.lsl, o.usl);
    let (ol, ou) = expected(cap.mean, cap.sigma_overall, o.lsl, o.usl);
    let mut ppm = ReportTable::new("Performance (ppm)");
    ppm.text(
        "Outside",
        ["Below LSL", "Above USL", "Total"].map(String::from),
    )
    .num("Observed", [below, above, total(below, above)])
    .num("Expected within", [wl * 1e6, wu * 1e6, total(wl, wu) * 1e6])
    .num(
        "Expected overall",
        [ol * 1e6, ou * 1e6, total(ol, ou) * 1e6],
    );
    let verdict = if cap.cpk >= 1.33 {
        "capable (Cpk ≥ 1.33)"
    } else if cap.cpk >= 1.0 {
        "marginally capable (Cpk between 1 and 1.33)"
    } else {
        "not capable (Cpk below 1)"
    };
    let conclusion = format!(
        "Cpk = {} ({} % CI {} – {}), Ppk = {}: the process is {verdict}; expected {} ppm outside the specification (overall sigma).",
        f3(cap.cpk),
        fmt(100.0 * o.conf_level),
        f3(cap.cpk_ci.0),
        f3(cap.cpk_ci.1),
        f3(cap.ppk),
        fmt((total(ol, ou) * 1e6).round()),
    );

    // Data sheet: the values, then the two normal curves on a grid.
    let (lo, hi) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let s = cap.sigma_within.max(cap.sigma_overall);
    let mut x0 = lo.min(cap.mean - 4.0 * s);
    let mut x1 = hi.max(cap.mean + 4.0 * s);
    for v in [o.lsl, o.usl, Some(cap.target)].into_iter().flatten() {
        if v.is_finite() {
            x0 = x0.min(v);
            x1 = x1.max(v);
        }
    }
    let pad = 0.05 * (x1 - x0);
    let (x0, x1) = (x0 - pad, x1 + pad);
    let grid: Vec<f64> = (0..=200)
        .map(|i| x0 + (x1 - x0) * i as f64 / 200.0)
        .collect();
    let pdf = |sd: f64| {
        let d = Distribution::Normal { mean: cap.mean, sd };
        grid.iter().map(|&x| d.pdf(x)).collect::<Vec<_>>()
    };
    let (within_pdf, overall_pdf) = (pdf(cap.sigma_within), pdf(cap.sigma_overall));
    // Height of the specification lines: above the normal curves and the histogram bars
    // (estimated with Sturges' and the square-root number of bins).
    let tallest_bar = |bins: usize| {
        let width = (hi - lo) / bins as f64;
        if width <= 0.0 || !width.is_finite() {
            return 0.0;
        }
        let mut counts = vec![0usize; bins];
        for &v in &values {
            counts[(((v - lo) / width) as usize).min(bins - 1)] += 1;
        }
        counts.into_iter().max().unwrap_or(0) as f64 / (n * width)
    };
    let sturges = (n.log2().ceil() as usize + 1).max(1);
    let root = (n.sqrt().ceil() as usize).max(1);
    let height = 1.05
        * within_pdf
            .iter()
            .chain(&overall_pdf)
            .copied()
            .chain([tallest_bar(sturges), tallest_bar(root)])
            .filter(|v| v.is_finite())
            .fold(0.0, f64::max);
    let at = |v: Option<f64>| vec![v.unwrap_or(nan); 2];
    let columns = vec![
        data_column(
            0,
            "Observation",
            "",
            ColumnRole::X,
            "Values",
            (1..=values.len()).map(|i| i as f64).collect(),
        ),
        data_column(1, "Value", "", ColumnRole::Y, "Values", values.clone()),
        data_column(2, "x", "", ColumnRole::X, "Normal curves", grid.clone()),
        data_column(3, "Within", "", ColumnRole::Y, "Normal curves", within_pdf),
        data_column(
            4,
            "Overall",
            "",
            ColumnRole::Y,
            "Normal curves",
            overall_pdf,
        ),
        data_column(5, "LSL", "", ColumnRole::X, "Specification", at(o.lsl)),
        data_column(
            6,
            "Target",
            "",
            ColumnRole::X,
            "Specification",
            at(Some(cap.target).filter(|t| t.is_finite())),
        ),
        data_column(7, "USL", "", ColumnRole::X, "Specification", at(o.usl)),
        data_column(
            8,
            "Height",
            "",
            ColumnRole::Y,
            "Specification",
            vec![0.0, height],
        ),
    ];
    let mut hist = Plot::new("", "A", "B", 0).with_kind(PlotKind::Histogram);
    hist.name = "Data".into();
    hist.stat.normalize = HistNorm::Density;
    let mut within = Plot::new("", "C", "D", 0);
    // Names without numbers: a run with other options changes the sigmas (they are in the
    // report).
    within.name = "Within σ".into();
    within.line = LineStyle::solid(Color::rgb(0x30, 0x30, 0x30), 1.5);
    let mut overall = Plot::new("", "C", "E", 0);
    overall.name = "Overall σ".into();
    overall.line = LineStyle::solid(ORANGE, 1.5);
    overall.line.dash = Dash::Dash;
    let mut plots = vec![(Src::Data, hist), (Src::Data, within), (Src::Data, overall)];
    // The specification limits and the target as vertical lines from the data sheet, so they
    // follow the options when the analysis runs again.
    for (name, x, color) in [("LSL", "F", RED), ("Target", "G", GREEN), ("USL", "H", RED)] {
        let mut s = Plot::new("", x, "I", 0);
        s.name = name.into();
        s.line = LineStyle::solid(color, 1.25);
        if name != "Target" {
            s.line.dash = Dash::Dash;
        }
        plots.push((Src::Data, s));
    }
    let graph = GraphPlan {
        title: "Process capability".into(),
        x_title: "Value".into(),
        y_title: "Density".into(),
        plots,
        legend: Some(LegendPosition::OutsideRight),
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test: StatTest::Capability,
            tables: vec![idx, data, ppm],
            conclusion,
        },
        extra: Extra {
            data: Some(("CapabilityData", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

/// A number with three decimals ("–" if not finite).
fn f3(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.3}")
    } else {
        "–".into()
    }
}

#[cfg(test)]
mod tests {
    use novaplot_data::ColumnMeta;

    use super::*;
    use crate::{Project, Session};

    fn session(cols: Vec<(&str, Vec<f64>)>) -> Session {
        let mut s = Session::new(Project::empty());
        let mut wb = crate::empty_workbook("Data");
        wb.columns = cols
            .into_iter()
            .enumerate()
            .map(|(i, (name, v))| {
                Column::from_f64(v).with_meta(ColumnMeta {
                    short_name: novaplot_io::csv::short_name(i),
                    long_name: name.into(),
                    ..ColumnMeta::default()
                })
            })
            .collect();
        s.add_workbook(wb);
        s
    }

    /// Deterministic noise in [−0.5, 0.5).
    fn noise(i: usize) -> f64 {
        ((i * 37 + 11) % 23) as f64 / 23.0 - 0.5
    }

    /// Runs `test` on `input` with options `set` as one undo step (checked with undo and
    /// redo). Returns the report, the report sheet, the data sheet and the graph.
    fn run(
        s: &mut Session,
        test: StatTest,
        input: StatInput,
        set: &[(&str, &str)],
    ) -> (StatReport, usize, usize, usize) {
        let mut options = StatOptions::default();
        for (k, v) in set {
            options.set(k, v).unwrap();
        }
        let spec = crate::TestSpec {
            book: 0,
            test,
            input,
            options,
        };
        let before = s.project.clone();
        let steps = s.history.undo_steps();
        let report = s.compute_test(&spec).unwrap();
        let sheet = s.run_test(&spec).unwrap();
        assert_eq!(s.history.undo_steps(), steps + 1, "one undo step");
        let after = s.project.clone();
        s.execute("edit.undo").unwrap();
        assert!(s.project == before, "undo restores the project");
        s.execute("edit.redo").unwrap();
        assert!(s.project == after, "redo");
        let data = s.project.workbooks.len() - 1;
        (report, sheet, data, s.project.graphs.len() - 1)
    }

    fn table<'a>(r: &'a StatReport, t: &str, c: &str) -> &'a [f64] {
        r.table(t).unwrap().numbers(c).unwrap()
    }

    #[test]
    fn xbar_r_matches_the_library_and_marks_the_signals() {
        // 20 subgroups of 4; subgroups 15–20 shifted up by 0.6.
        let v: Vec<f64> = (0..80)
            .map(|i| 10.0 + noise(i) + if i >= 56 { 0.6 } else { 0.0 })
            .collect();
        let groups: Vec<Vec<f64>> = v.chunks(4).map(<[f64]>::to_vec).collect();
        let lib = spc::xbar_r(&groups, &ChartOptions::default()).unwrap();
        let mut s = session(vec![("Value", v.clone())]);
        let (r, sheet, data, g) = run(
            &mut s,
            StatTest::XbarR,
            StatInput::Columns(vec![0]),
            &[("subgroup_size", "4")],
        );
        assert!(s.project.workbooks[sheet].name.contains("ControlChart1"));
        let t = "Control limits";
        assert_eq!(
            table(&r, t, "Centre"),
            [lib.location.center[0], lib.dispersion.center[0]]
        );
        assert_eq!(
            table(&r, t, "LCL"),
            [lib.location.lcl[0], lib.dispersion.lcl[0]]
        );
        assert_eq!(
            table(&r, t, "UCL"),
            [lib.location.ucl[0], lib.dispersion.ucl[0]]
        );
        let est = r.table("Estimates").unwrap().texts("Value").unwrap();
        assert_eq!(est[1], fmt(lib.sigma));

        // The violations are the Western Electric signals of the X̄ chart.
        let mut want: Vec<(usize, usize)> = spc::western_electric(&lib.location.z_scores())
            .iter()
            .enumerate()
            .flat_map(|(k, pts)| pts.iter().map(move |&i| (i, k)))
            .collect();
        want.sort_by_key(|w| w.0);
        assert!(!want.is_empty(), "the shift fires a rule");
        let points = table(&r, "Violations", "Point");
        assert_eq!(
            points,
            want.iter().map(|w| (w.0 + 1) as f64).collect::<Vec<_>>()
        );
        let rules = r.table("Violations").unwrap().texts("Rule").unwrap();
        assert!(rules[0].starts_with(&format!("WE{}", want[0].1 + 1)));
        assert!(r.conclusion.starts_with("Not in statistical control"));

        // Data sheet and graph: two panels, the statistic, the red signals and the limits.
        let wb = &s.project.workbooks[data];
        assert!(wb.name.contains("ControlChartData1"));
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 2, "X̄ and R panels");
        let l = &graph.layers[0];
        assert_eq!(l.plots[0].kind, PlotKind::LineSymbol);
        assert_eq!(l.plots[0].source, wb.name);
        assert!(l.references.is_empty(), "no fixed lines");
        assert_eq!(
            l.plots.len(),
            5,
            "statistic, signals, centre line and limits"
        );
        let ucl = wb.column(&l.plots[3].y_column).unwrap().to_f64_vec();
        assert_eq!(ucl.len(), 40, "a step per point");
        assert!(ucl.iter().all(|&v| v == lib.location.ucl[0]));
        let red = &l.plots[1];
        assert_eq!(red.symbol.fill, RED);
        let marked = wb.column(&red.y_column).unwrap().to_f64_vec();
        for (i, m) in marked.iter().enumerate() {
            assert_eq!(
                m.is_finite(),
                want.iter().any(|w| w.0 == i),
                "point {} marked",
                i + 1
            );
        }
        assert_eq!(graph.layers[1].plots[0].y_column, "G", "R statistic");

        // The same subgroups as indexed data and as one column per subgroup.
        let ids: Vec<f64> = (0..80).map(|i| (i / 4) as f64).collect();
        let mut s2 = session(vec![("Value", v), ("Subgroup", ids)]);
        let indexed = s2
            .compute_test(&crate::TestSpec {
                book: 0,
                test: StatTest::XbarR,
                input: StatInput::Indexed {
                    values: 0,
                    groups: vec![1],
                },
                options: StatOptions::default(),
            })
            .unwrap();
        assert_eq!(indexed.tables, r.tables);
        let cols: Vec<(&str, Vec<f64>)> = groups.iter().map(|g| ("G", g.clone())).collect();
        let s3 = session(cols);
        let wide = s3
            .compute_test(&crate::TestSpec {
                book: 0,
                test: StatTest::XbarR,
                input: StatInput::Columns((0..20).collect()),
                options: StatOptions::default(),
            })
            .unwrap();
        assert_eq!(wide.tables, r.tables);
        s2.run_test(&crate::TestSpec {
            book: 0,
            test: StatTest::XbarR,
            input: StatInput::Indexed {
                values: 0,
                groups: vec![1],
            },
            options: StatOptions::default(),
        })
        .unwrap();
    }

    #[test]
    fn p_chart_with_varying_sizes_draws_step_limits() {
        let n: Vec<f64> = (0..25).map(|i| 100.0 + (i % 5) as f64 * 20.0).collect();
        let d: Vec<f64> = (0..25)
            .map(|i| if i == 20 { 30.0 } else { 5.0 + (i % 4) as f64 })
            .collect();
        let lib = spc::p_chart(&d, &n, &AttributeOptions::default()).unwrap();
        let mut s = session(vec![("Defective", d), ("Inspected", n)]);
        let (r, _, _, g) = run(
            &mut s,
            StatTest::PChart,
            StatInput::Columns(vec![0, 1]),
            &[("rules", "none")],
        );
        assert_eq!(table(&r, "Control limits", "Centre"), [lib.center[0]]);
        assert!(
            table(&r, "Control limits", "UCL")[0].is_nan(),
            "limits vary"
        );
        assert_eq!(
            table(&r, "Violations", "Point"),
            lib.beyond_limits()
                .iter()
                .map(|&i| (i + 1) as f64)
                .collect::<Vec<_>>()
        );
        assert!(r.table("Violations").unwrap().texts("Rule").unwrap()[0] == BEYOND);
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 1);
        let l = &graph.layers[0];
        assert!(l.references.is_empty());
        assert_eq!(
            l.plots.len(),
            5,
            "statistic, signals, centre line, UCL and LCL steps"
        );

        // np chart: given np̄ and a constant size.
        let mut o = StatOptions::default();
        o.set("subgroup_size", "50").unwrap();
        o.set("mean", "2.5").unwrap();
        let counts = vec![1.0, 2.0, 3.0, 9.0, 2.0];
        let s = session(vec![("D", counts.clone())]);
        let r = s
            .compute_test(&crate::TestSpec {
                book: 0,
                test: StatTest::NpChart,
                input: StatInput::Columns(vec![0]),
                options: o,
            })
            .unwrap();
        let lib = spc::np_chart(
            &counts,
            50.0,
            &AttributeOptions {
                baseline: AttributeBaseline::Given(0.05),
                ..AttributeOptions::default()
            },
        )
        .unwrap();
        assert_eq!(table(&r, "Control limits", "UCL"), [lib.ucl[0]]);
    }

    #[test]
    fn i_mr_phase_one_and_input_errors() {
        let v: Vec<f64> = (0..30)
            .map(|i| 5.0 + noise(i) + if i >= 20 { 1.5 } else { 0.0 })
            .collect();
        let lib = spc::individuals_mr(
            &v,
            &ChartOptions {
                baseline: Baseline::PhaseOne(20),
                ..ChartOptions::default()
            },
        )
        .unwrap();
        let mut s = session(vec![("x", v), ("y", vec![1.0; 30])]);
        let (r, _, _, g) = run(
            &mut s,
            StatTest::IndividualsMr,
            StatInput::Columns(vec![0]),
            &[("phase_one", "20"), ("rules", "nelson")],
        );
        assert_eq!(table(&r, "Control limits", "UCL")[0], lib.location.ucl[0]);
        assert_eq!(table(&r, "Control limits", "UCL")[1], lib.dispersion.ucl[1]);
        assert!(table(&r, "Violations", "Point").contains(&21.0));
        assert_eq!(s.project.graphs[g].layers.len(), 2);

        let mut o = StatOptions::default();
        o.set("mean", "5").unwrap();
        let err = |test, input, o: &StatOptions| {
            s.compute_test(&crate::TestSpec {
                book: 0,
                test,
                input,
                options: o.clone(),
            })
            .unwrap_err()
        };
        assert!(err(StatTest::IndividualsMr, StatInput::Columns(vec![0]), &o).contains("sigma"));
        let d = StatOptions::default();
        assert!(
            err(StatTest::IndividualsMr, StatInput::Columns(vec![0, 1]), &d).contains("one column")
        );
        assert!(err(StatTest::PChart, StatInput::Columns(vec![0]), &d).contains("sample-size"));
        assert!(
            err(StatTest::Capability, StatInput::Columns(vec![0]), &d).contains("specification")
        );
    }

    #[test]
    fn capability_matches_the_library() {
        let v: Vec<f64> = (0..60).map(|i| 50.0 + 0.1 * noise(i)).collect();
        let groups: Vec<Vec<f64>> = v.chunks(5).map(<[f64]>::to_vec).collect();
        let sigma = spc::xbar_r(&groups, &ChartOptions::default())
            .unwrap()
            .sigma;
        let spec = SpecLimits {
            lsl: Some(49.9),
            usl: Some(50.12),
            target: None,
        };
        let lib = spc::capability(&v, sigma, &spec, 0.95).unwrap();
        let mut s = session(vec![("L", v.clone())]);
        let (r, sheet, _, g) = run(
            &mut s,
            StatTest::Capability,
            StatInput::Columns(vec![0]),
            &[("lsl", "49.9"), ("usl", "50.12")],
        );
        assert!(s.project.workbooks[sheet].name.contains("Capability1"));
        let t = "Capability indices";
        assert_eq!(
            table(&r, t, "Value"),
            [
                lib.cp, lib.cpk, lib.cpl, lib.cpu, lib.pp, lib.ppk, lib.ppl, lib.ppu, lib.cpm
            ]
        );
        assert_eq!(table(&r, t, "Lower CL")[..2], [lib.cp_ci.0, lib.cpk_ci.0]);
        assert_eq!(table(&r, t, "Upper CL")[..2], [lib.cp_ci.1, lib.cpk_ci.1]);
        let p = table(&r, "Process data", "Value");
        assert_eq!(p[2..4], [lib.sigma_within, lib.sigma_overall]);
        // Expected ppm above the USL with the overall sigma: 1 − Φ((USL − x̄)/s).
        let z = (50.12 - lib.mean) / lib.sigma_overall;
        let ppm = table(&r, "Performance (ppm)", "Expected overall")[1];
        let want = Distribution::Normal { mean: 0.0, sd: 1.0 }.sf(z) * 1e6;
        assert!((ppm - want).abs() < 1e-9 * want.max(1.0));
        let graph = &s.project.graphs[g];
        let l = &graph.layers[0];
        assert_eq!(l.plots[0].kind, PlotKind::Histogram);
        assert_eq!(
            l.plots.len(),
            6,
            "histogram, two normal curves, LSL, target and USL"
        );
        let data = s
            .project
            .workbooks
            .iter()
            .find(|w| w.name.contains("CapabilityData1"))
            .unwrap();
        let x = |p: usize| data.column(&l.plots[p].x_column).unwrap().to_f64_vec()[0];
        assert_eq!([x(3), x(4), x(5)], [49.9, lib.target, 50.12]);
        let height = data.column(&l.plots[3].y_column).unwrap().to_f64_vec();
        assert!(height[0] == 0.0 && height[1] > 0.0);

        // Individuals: the moving-range sigma.
        let mr = spc::individuals_mr(&v, &ChartOptions::default())
            .unwrap()
            .sigma;
        let mut o = StatOptions::default();
        for (k, x) in [("subgroup_size", "1"), ("usl", "50.12")] {
            o.set(k, x).unwrap();
        }
        let r = s
            .compute_test(&crate::TestSpec {
                book: 0,
                test: StatTest::Capability,
                input: StatInput::Columns(vec![0]),
                options: o,
            })
            .unwrap();
        assert_eq!(table(&r, "Process data", "Value")[2], mr);
        assert!(
            table(&r, "Capability indices", "Value")[0].is_nan(),
            "no Cp one-sided"
        );
    }
}
