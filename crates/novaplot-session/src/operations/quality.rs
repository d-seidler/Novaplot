//! Control charts and process capability as operations (`quality.<chart>`, QOL-08a): the
//! X̄–R, X̄–S, I-MR, p, np, c and u charts and the capability analysis of Statistics →
//! Quality, one operation each.
//!
//! Each makes its report sheet (`ControlChart1`, `Capability1`) and a data sheet for its graph
//! (`ControlChartData1`, `CapabilityData1`), computed by [`crate::quality`]. Only the rows that
//! count take part (not masked, not left out by the row filter). The graph is not part of the
//! operation: [`Session::run_test`] adds it after the operation ran, reading the data sheet by
//! name, so its data follow the results when the record runs again.
//!
//! The option names are those of [`StatOptions::set`], which reads and checks them. Indexed
//! data (a value column and a subgroup id column) is given as the input columns, values first,
//! with the option `indexed`.

use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::stat_models::GraphPlan;
use crate::stat_tests::{
    StatFamily, StatInput, StatOptions, StatTest, TestSpec, counted_sheet, input_text,
    tables_to_columns,
};
use crate::{OpResult, Project, RunRules, Session, empty_workbook, sheet_address};

/// Run (sensitizing) rules a control chart is checked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunRulesKind {
    /// Only points beyond the control limits.
    None,
    /// Western Electric rules 1–4.
    #[default]
    WesternElectric,
    /// Nelson rules 1–8.
    Nelson,
}

novaplot_core::choice_enum!(RunRulesKind {
    None => ("none", "Limits only"),
    WesternElectric => ("western_electric", "Western Electric"),
    Nelson => ("nelson", "Nelson"),
});

/// Options of the control charts ([`QualityOp`] of a chart).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlChartOptions {
    /// The input is indexed: the first column holds the values, the second the subgroup ids
    /// (X̄–R and X̄–S).
    pub indexed: bool,
    /// Subgroup size a single column is cut into (X̄–R, X̄–S), or the constant sample size
    /// of the np chart without a size column.
    pub subgroup_size: i64,
    /// Number of leading points the limits are estimated from (phase I); 0 = all.
    pub phase_one: i64,
    /// Known process mean (p, np, c, u: the known centre line); `None`: estimated.
    pub mean: Option<f64>,
    /// Known process sigma of the X̄ and I charts (with `mean`); `None`: estimated.
    pub sigma: Option<f64>,
    /// Run rules the location chart is checked with.
    pub rules: RunRulesKind,
}

impl Default for ControlChartOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default(), false)
    }
}

impl ControlChartOptions {
    /// The control chart options in `o` (`indexed`: the input is indexed).
    pub fn from_stat(o: &StatOptions, indexed: bool) -> Self {
        Self {
            indexed,
            subgroup_size: int(o.subgroup_size),
            phase_one: int(o.phase_one),
            mean: o.process_mean,
            sigma: o.sigma,
            rules: match o.rules {
                RunRules::None => RunRulesKind::None,
                RunRules::WesternElectric => RunRulesKind::WesternElectric,
                RunRules::Nelson => RunRulesKind::Nelson,
            },
        }
    }
}

novaplot_core::inspectable!(ControlChartOptions, "Control chart", "Options of the X̄–R, X̄–S, I-MR, p, np, c and u control charts.", {
    essentials ["indexed", "subgroup_size", "phase_one", "rules"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the second the subgroup ids. Off: one column cut into subgroups, or one column per subgroup.", section = Data;
        subgroup_size: "Subgroup size", "Number of consecutive values per subgroup when one column is cut into subgroups (an incomplete last subgroup is left out); the constant sample size of the np chart without a size column.", kind = PropKind::Int { min: 1, max: 100 }, section = Data;
        phase_one: "Phase-I points", "Number of leading points (subgroups) the control limits are estimated from; 0 uses all points.", kind = PropKind::Int { min: 0, max: 1_000_000 }, section = Data;
        mean: "Process mean (known)", "Known process mean; with σ it replaces the estimate. For the p, np, c and u charts the known centre line (proportion, number defective, defects, defects per unit). Empty: estimated.", section = Advanced;
        sigma: "σ (known)", "Known process standard deviation of the X̄ and I charts, given together with the mean. Empty: estimated.", section = Advanced;
        rules: "Run rules", "Rules the chart is checked with: only the control limits, the Western Electric rules 1–4 or the Nelson rules 1–8.", section = Data;
    }
    children {}
    lists {}
});

/// Options of the capability analysis ([`QualityOp`] of [`StatTest::Capability`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CapabilityOptions {
    /// The input is indexed: the first column holds the values, the second the subgroup ids.
    pub indexed: bool,
    /// Subgroup size a single column is cut into; 1: individuals with the moving-range sigma.
    pub subgroup_size: i64,
    /// Lower specification limit.
    pub lsl: Option<f64>,
    /// Upper specification limit.
    pub usl: Option<f64>,
    /// Target; `None`: the middle of the limits.
    pub target: Option<f64>,
    /// Confidence level of the intervals of Cp and Cpk.
    pub conf_level: f64,
}

impl Default for CapabilityOptions {
    fn default() -> Self {
        Self::from_stat(&StatOptions::default(), false)
    }
}

impl CapabilityOptions {
    /// The capability options in `o` (`indexed`: the input is indexed).
    pub fn from_stat(o: &StatOptions, indexed: bool) -> Self {
        Self {
            indexed,
            subgroup_size: int(o.subgroup_size),
            lsl: o.lsl,
            usl: o.usl,
            target: o.target,
            conf_level: o.conf_level,
        }
    }
}

novaplot_core::inspectable!(CapabilityOptions, "Process capability", "Options of the process capability analysis (Cp, Cpk, Pp, Ppk, Cpm).", {
    essentials ["subgroup_size", "lsl", "usl", "target"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the second the subgroup ids. Off: one column cut into subgroups, or one column per subgroup.", section = Advanced;
        subgroup_size: "Subgroup size", "Number of consecutive values per subgroup when one column is cut into subgroups; 1 treats the values as individuals and takes the moving-range sigma.", kind = PropKind::Int { min: 1, max: 100 }, section = Data;
        lsl: "LSL", "Lower specification limit; give at least one of the limits.", section = Data;
        usl: "USL", "Upper specification limit; give at least one of the limits.", section = Data;
        target: "Target", "Target value of Cpm. Empty: the middle of the limits.", section = Data;
        conf_level: "Confidence level", "Level of the confidence intervals of Cp and Cpk, between 0 and 1.", section = Advanced;
    }
    children {}
    lists {}
});

/// `v` as an option number.
fn int(v: usize) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Operation id of quality analysis `test` (`quality.xbar_r`), `None` for the other analyses.
pub fn quality_op_id(test: StatTest) -> Option<&'static str> {
    use StatTest::*;
    Some(match test {
        XbarR => "quality.xbar_r",
        XbarS => "quality.xbar_s",
        IndividualsMr => "quality.i_mr",
        PChart => "quality.p_chart",
        NpChart => "quality.np_chart",
        CChart => "quality.c_chart",
        UChart => "quality.u_chart",
        Capability => "quality.capability",
        _ => return None,
    })
}

/// The analysis options of `options` (an options type of this file as JSON), read and checked
/// by [`StatOptions::set`], and whether the input is indexed.
fn stat_options(options: &Json) -> OpResult<(StatOptions, bool)> {
    let mut o = StatOptions::default();
    let mut indexed = false;
    let Json::Object(map) = options else {
        return Err(format!("Options must be an object, got {options}."));
    };
    for (key, value) in map {
        match (key.as_str(), value) {
            ("indexed", v) => indexed = v.as_bool().unwrap_or(false),
            // `None`: estimated (or the default of the analysis).
            (_, Json::Null) => {}
            (_, Json::String(s)) => o.set(key, s)?,
            (_, v) => o.set(key, &v.to_string())?,
        }
    }
    Ok((o, indexed))
}

/// One control chart or the capability analysis (`quality.<chart>`): report and data sheet of
/// the analysis on the input columns.
pub struct QualityOp(pub StatTest);

impl Operation for QualityOp {
    fn id(&self) -> &'static str {
        quality_op_id(self.0).expect("a quality operation")
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn description(&self) -> &'static str {
        use StatTest::*;
        match self.0 {
            XbarR | XbarS => {
                "Control chart of subgroup means with ranges (X̄–R) or standard deviations (X̄–S): one column cut into subgroups, one column per subgroup, or values and subgroup ids with 'indexed'. A report sheet with limits and run-rule violations and a data sheet for the chart."
            }
            IndividualsMr => {
                "Individuals and moving-range control chart of one column in time order: a report sheet with limits and run-rule violations and a data sheet for the chart."
            }
            PChart | UChart => {
                "Attribute control chart of the counts column, then the sample-size column: a report sheet with limits and violations and a data sheet for the chart."
            }
            NpChart => {
                "np control chart of the number defective (counts, optionally the constant sample sizes, else the subgroup size): a report sheet with limits and violations and a data sheet for the chart."
            }
            CChart => {
                "c control chart of one column of defect counts: a report sheet with limits and violations and a data sheet for the chart."
            }
            _ => {
                "Process capability (Cp, Cpk, Pp, Ppk, Cpm, expected ppm) of one column cut into subgroups, one column per subgroup, or values and subgroup ids with 'indexed': a report sheet and a data sheet with the values and normal curves."
            }
        }
    }
    fn default_options(&self) -> Json {
        let v = if self.0.family() == StatFamily::Capability {
            serde_json::to_value(CapabilityOptions::default())
        } else {
            serde_json::to_value(ControlChartOptions::default())
        };
        v.expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        if self.0.family() == StatFamily::Capability {
            schema_of::<CapabilityOptions>()
        } else {
            schema_of::<ControlChartOptions>()
        }
    }
    fn option_relevant(&self, _options: &Json, key: &str) -> bool {
        if key == "indexed" {
            return !self.0.input().columns_only();
        }
        self.0.options().contains(&key)
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let (o, indexed) = read_stat_options(self.0, options)?;
        compute(project, inputs, self.0, self.id(), &o, indexed)
    }
}

/// `options` of the operation of quality analysis `test`, read by its options type into
/// analysis options, and whether the input is indexed.
pub(crate) fn read_stat_options(test: StatTest, options: &Json) -> OpResult<(StatOptions, bool)> {
    let options = if test.family() == StatFamily::Capability {
        serde_json::to_value(read_options::<CapabilityOptions>(options)?)
    } else {
        serde_json::to_value(read_options::<ControlChartOptions>(options)?)
    };
    stat_options(&options.map_err(|e| e.to_string())?)
}

/// Report and data sheet of quality analysis `test` on `inputs` with `o`.
fn compute(
    project: &Project,
    inputs: &Inputs,
    test: StatTest,
    id: &str,
    o: &StatOptions,
    indexed: bool,
) -> OpResult<Output> {
    let (wb, cols, _) = inputs.resolve(project)?;
    let input = match cols.split_first() {
        Some((&values, groups)) if indexed => StatInput::Indexed {
            values,
            groups: groups.to_vec(),
        },
        _ => StatInput::Columns(cols.clone()),
    };
    let model = crate::quality::compute(&counted_sheet(wb), test, &input, o)?;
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
    let mut sheet = empty_workbook(&report_name);
    sheet.columns = tables_to_columns(&report.tables, &report.conclusion);
    sheet.metadata = vec![
        ("source".into(), wb.name.clone()),
        ("analysis".into(), test.label().into()),
        ("input".into(), input_text(wb, &input)),
        ("conclusion".into(), report.conclusion.clone()),
    ];
    let mut sheets = vec![sheet];
    if let Some((prefix, columns)) = model.extra.data {
        // Run again, the data sheet keeps naming the report of the latest record of this
        // analysis on these inputs (`run_test` corrects it for a new run).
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
    Ok(Output {
        columns: Vec::new(),
        sheets,
        message: format!("{}: {}", test.label(), report.conclusion),
        warnings: Vec::new(),
    })
}

/// The operation of quality analysis `test` with its options from `o` (`indexed`: the input
/// is indexed).
fn operation_of(test: StatTest, o: &StatOptions, indexed: bool) -> OpResult<(&'static str, Json)> {
    let id = quality_op_id(test)
        .ok_or_else(|| format!("{} is not a quality analysis.", test.label()))?;
    let options = if test.family() == StatFamily::Capability {
        // Options are stored as JSON, which has no NaN or infinity (they become null).
        if !o.conf_level.is_finite() {
            return Err(format!(
                "'conf_level' must be a number, got '{}'.",
                o.conf_level
            ));
        }
        serde_json::to_value(CapabilityOptions::from_stat(o, indexed))
    } else {
        serde_json::to_value(ControlChartOptions::from_stat(o, indexed))
    };
    Ok((id, options.map_err(|e| e.to_string())?))
}

impl Session {
    /// The quality part of [`Session::run_test`]: runs the control chart or capability
    /// analysis of `spec` through its operation (report and data sheet, recorded), then adds
    /// `graphs` (computed by the caller; not recorded) in the same undo step. Returns the
    /// index of the report sheet.
    pub(crate) fn run_quality(
        &mut self,
        spec: &TestSpec,
        graphs: Vec<GraphPlan>,
    ) -> OpResult<usize> {
        let wb = self.workbook(spec.book)?;
        let (cols, indexed) = match &spec.input {
            StatInput::Columns(cols) => (cols.clone(), false),
            StatInput::Indexed { values, groups } => (
                std::iter::once(*values)
                    .chain(groups.iter().copied())
                    .collect(),
                true,
            ),
        };
        let columns = cols
            .iter()
            .map(|&c| {
                wb.columns
                    .get(c)
                    .map(|c| c.meta.short_name.clone())
                    .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
            })
            .collect::<OpResult<Vec<_>>>()?;
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns,
            x: None,
            range: None,
        };
        let (op, options) = operation_of(spec.test, &spec.options, indexed)?;
        let label = spec.test.label();
        self.group(label, |s| {
            let out = s.run_operation(op, inputs, options)?;
            let report = out.sheets[0];
            let report_name = s.project.workbooks[report].name.clone();
            let data_name = match out.sheets.get(1) {
                Some(&d) => {
                    let source = ("source".to_owned(), report_name.clone());
                    if s.project.workbooks[d].metadata.first() != Some(&source) {
                        s.transact(label, None, |s| {
                            s.project.workbooks[d].metadata = vec![source];
                            Ok(())
                        })?;
                    }
                    s.project.workbooks[d].name.clone()
                }
                None => String::new(),
            };
            s.add_planned_graphs(&report_name, &data_name, graphs);
            s.active_book = Some(report);
            Ok(report)
        })
    }
}
