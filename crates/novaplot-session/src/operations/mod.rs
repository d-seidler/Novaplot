//! Operations: one interface for every analysis, stored with its result and re-runnable
//! (ARCHITECTURE.md §2.6, ROADMAP F-4).
//!
//! An [`Operation`] computes its result from the project without changing it
//! ([`Operation::compute`] is pure, so it can run for a preview or on another thread), and the
//! session applies the result as one undo step ([`Session::run_operation`]). Every applied
//! result is described by an [`OperationRecord`] in the project: which operation, with which
//! options, on which inputs, and which columns it made. With the record the session can run it
//! again ([`Session::rerun`], [`Session::rerun_with`]) or on other data
//! ([`Session::repeat_on`]); records in [`Mode::Auto`] run again by themselves when one of
//! their input columns changes, like a column formula.
//!
//! Options are serde JSON at the interface (stored in records and sent by AI clients); each
//! operation reads them into its own options type, whose `Inspect` description gives the
//! labels and help of the options form, tooltips and the MCP schema.

mod analysis_job;
mod describe;
mod diffraction;
mod filter;
mod fit;
pub(crate) mod fit_evaluate;
mod from_graph;
mod gridding;
mod math;
mod peaks;
mod pole;
mod quality;
mod reshape;
mod signal;
mod smooth;
mod stats;
#[cfg(test)]
mod tests_deps;
#[cfg(test)]
mod tests_diffraction;
#[cfg(test)]
mod tests_fit;
#[cfg(test)]
mod tests_from_graph;
#[cfg(test)]
mod tests_gridding;
#[cfg(test)]
mod tests_math;
#[cfg(test)]
mod tests_outputs;
#[cfg(test)]
mod tests_peaks;
#[cfg(test)]
mod tests_quality;
#[cfg(test)]
mod tests_reshape;
#[cfg(test)]
mod tests_signal;
#[cfg(test)]
mod tests_signal_pane;
#[cfg(test)]
mod tests_stats;
#[cfg(test)]
mod tests_stats_outputs;
#[cfg(test)]
mod tests_tf;
#[cfg(test)]
mod tests_timeseries;
mod tf;
mod timeseries;

use novaplot_core::DocId;
use novaplot_core::props::{Schema, TypeSchema};
use novaplot_data::Column;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::formulas::{ColKey, Recalc};
use crate::{OpResult, Project, Session, Workbook};

pub use describe::{DescribeOp, DescribeOptions};
pub use diffraction::{
    ALN_LATTICE, BreadthKind, BroadeningKind, DiffractionOp, GAN_LATTICE, HklSource,
    InstrumentKind, LatticeOptions, Material, PeakMethod, PeakTableOptions, ReferenceOptions,
    ReflectionKind, RockingOptions, SeriesOptions, SizeStrainOptions, StripKa2Options, XrdStep,
};
pub use filter::{FilterOp, FilterOptions};
pub use fit::{FitDestination, FitKind, FitOp, FitOptions, FitParamOptions};
pub use fit_evaluate::{
    EvaluateFitOp, EvaluationKind, EvaluationOptions, EvaluationPoints, EvaluationTarget,
};
pub use gridding::{GridOptions, GridPlot, GridXyzOp};
pub use math::{
    DerivativeKind, DifferentiateOp, DifferentiateOptions, IntegrateOp, IntegrateOptions,
    IntegrationKind, InterpolateOp, InterpolateOptions, InterpolationKind, NormalizeKind,
    NormalizeOp, NormalizeOptions,
};
pub use peaks::{BackgroundKind, BaselineKind, LimitsKind, PeaksOp, PeaksOptions, ShapeKind};
pub use quality::{CapabilityOptions, ControlChartOptions, QualityOp, RunRulesKind, quality_op_id};
pub use reshape::{
    AggregateKind, JoinKind, KeepKind, ReduceKind, ReshapeKind, ReshapeOptions, ReshapeSheetOp,
};
pub use signal::{SignalAnalysisOp, SignalAnalysisOptions};
pub use smooth::{SmoothOp, SmoothOptions};
pub use stats::{
    AlternativeKind, AnovaTestOptions, CorrelationKind, CorrelationOptions, DistanceKind,
    DistributionOptions, HypothesisOptions, LeveneCenterKind, LinkageKind, MultivariateOptions,
    NonparametricOptions, PAdjustKind, PcaMatrixKind, PostHocKind, SsKind, StatTestOp,
    SurvivalOptions, analysis_of_op, analysis_op_id, stat_test_op_id,
};
pub(crate) use tf::counted_rows;
pub use tf::{
    DenoiseOptions, HilbertOptions, MotherWavelet, PeriodogramOptions, ScalingKind, StftOptions,
    ThresholdRule, TimeFrequencyOp, WaveletTransformOptions, WindowKind,
};
pub use timeseries::{
    ArimaEstimation, ArimaOp, ArimaOptions, AutocorrelationOp, AutocorrelationOptions,
    DecompositionKind, DecompositionOp, DecompositionOptions, ExpSmoothingModel, ExpSmoothingOp,
    ExpSmoothingOptions, KpssNullKind, UnitRootOp, UnitRootOptions,
};

/// What an operation works on: columns of one sheet, by short name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Inputs {
    /// The sheet.
    pub sheet: DocId,
    /// The data columns (short names), in the order the operation expects them.
    pub columns: Vec<String>,
    /// The X column (short name); `None`: the nearest X column to the left of the first data
    /// column, else the row numbers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    /// Only the rows whose X lies in `[lo, hi]` take part (the others count as masked);
    /// `None`: all rows. Set when an analysis runs on the visible part of a curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
}

impl Inputs {
    /// Column `y` of `sheet`.
    pub fn column(sheet: DocId, y: impl Into<String>) -> Self {
        Self {
            sheet,
            columns: vec![y.into()],
            x: None,
            range: None,
        }
    }

    /// The sheet and the indices of the data columns and of the X column, or why not.
    pub fn resolve<'p>(
        &self,
        p: &'p Project,
    ) -> OpResult<(&'p Workbook, Vec<usize>, Option<usize>)> {
        let wb = p.sheet(self.sheet).ok_or_else(|| {
            format!(
                "The sheet of this operation (id {}) no longer exists.",
                self.sheet
            )
        })?;
        let find = |name: &str| {
            wb.columns
                .iter()
                .position(|c| c.meta.short_name == name)
                .ok_or_else(|| format!("Worksheet {} has no column {name}.", wb.name))
        };
        let cols = self
            .columns
            .iter()
            .map(|c| find(c))
            .collect::<OpResult<Vec<_>>>()?;
        if cols.is_empty() {
            return Err("The operation needs a column.".into());
        }
        let x = self.x.as_deref().map(find).transpose()?;
        Ok((wb, cols, x))
    }

    /// The input columns as keys of the formula graph.
    fn keys(&self, p: &Project) -> Vec<ColKey> {
        let Some(wb) = p.sheet(self.sheet) else {
            return Vec::new();
        };
        self.columns
            .iter()
            .chain(&self.x)
            .map(|c| ColKey::new(&wb.name, c))
            .collect()
    }
}

/// What [`Operation::compute`] made: new columns for the input sheet, placed after its first
/// input column, and new sheets (reports, spectra, tables), placed after the last sheet of the
/// input sheet's workbook.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// The new columns (their short names are given when they are added).
    pub columns: Vec<Column>,
    /// The new sheets. Their sheet name ([`Workbook::sheet_name`], e.g. from
    /// `empty_workbook("Peaks")`) is numbered if the workbook has one of that name; the
    /// workbook part of the name is set when they are added.
    pub sheets: Vec<Workbook>,
    /// What was done, as a sentence; `{columns}` is replaced by the new columns' numbers.
    pub message: String,
    /// Things worth noticing (results computed, but with a caveat).
    pub warnings: Vec<String>,
}

/// What [`Session::run_operation`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct OpOutcome {
    /// Index of the sheet the result went into.
    pub sheet: usize,
    /// Indices of the new (or updated) columns in that sheet.
    pub columns: Vec<usize>,
    /// Indices of the new (or updated) sheets.
    pub sheets: Vec<usize>,
    /// Index of the record in [`Project::operations`].
    pub record: usize,
    /// What was done.
    pub message: String,
    /// Things worth noticing.
    pub warnings: Vec<String>,
}

/// When a record runs again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// When one of its input columns changes (as a column formula does).
    #[default]
    Auto,
    /// Only when asked ([`Session::rerun`]).
    Manual,
    /// Never: the result stays as it is.
    Frozen,
}

impl Mode {
    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Manual => "manual",
            Mode::Frozen => "frozen",
        }
    }

    /// The mode named `id`.
    pub fn from_id(id: &str) -> Option<Self> {
        [Mode::Auto, Mode::Manual, Mode::Frozen]
            .into_iter()
            .find(|m| m.id() == id)
    }
}

/// How a result was made: stored in the project, so it can be run again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationRecord {
    /// Id of the operation ([`Operation::id`]).
    pub op: String,
    /// Its options, as the operation reads them.
    pub options: Json,
    /// What it worked on.
    pub inputs: Inputs,
    /// The columns it made in the input sheet (short names).
    pub outputs: Vec<String>,
    /// The sheets it made (ids).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_sheets: Vec<DocId>,
    /// When it runs again.
    #[serde(default)]
    pub mode: Mode,
}

/// One analysis (smoothing, a filter, …). Implementations are stateless; options and inputs
/// come with every call.
pub trait Operation: Sync {
    /// Stable id (`"smooth"`, `"signal.filter"`), used in records, scripts and MCP.
    fn id(&self) -> &'static str;
    /// Name shown to users.
    fn label(&self) -> &'static str;
    /// What it does, in one sentence.
    fn description(&self) -> &'static str;
    /// The default options, as JSON.
    fn default_options(&self) -> Json;
    /// Labels, help texts and kinds of the options.
    fn options_schema(&self) -> TypeSchema;
    /// Whether option `key` matters for `options` (forms leave the others out; default: all).
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let _ = (options, key);
        true
    }
    /// Called inside the undo step of a new result, after its columns and sheets were added:
    /// for what belongs to the result but is not recorded, such as a graph or markers that
    /// show it (default: nothing). Not called when a record is re-run.
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let _ = (session, outcome, options);
        Ok(())
    }
    /// The options to keep in the record after `output` was computed with `options` (default:
    /// `options` unchanged). A fit keeps its fitted values and can remove transient details
    /// from the output before its sheets are added.
    fn recorded_options(&self, options: Json, output: &mut Output) -> Json {
        let _ = output;
        options
    }
    /// Carries what the user added to an output sheet over to its recomputed version when
    /// the record runs again (default: nothing; the new sheet replaces the old one). A peak
    /// table keeps hand-filled h, k, l columns.
    fn keep_on_rerun(&self, old: &Workbook, new: &mut Workbook) {
        let _ = (old, new);
    }
    /// The new columns go after the last column of the input sheet instead of after its first
    /// input column (default: after the input column).
    fn append_columns(&self, options: &Json) -> bool {
        let _ = options;
        false
    }
    /// The new sheets go into a new workbook named after this prefix (`Fit` → `Fit1`)
    /// instead of the input sheet's workbook (default: the input sheet's workbook).
    fn new_book(&self, options: &Json) -> Option<&'static str> {
        let _ = options;
        None
    }
    /// Updates display objects that refer to the recomputed output sheets.
    fn after_rerun(&self, project: &mut Project, previous: &OperationRecord) {
        let _ = (project, previous);
    }
    /// Name of the undo step for `options` (default: the label).
    fn undo_label(&self, options: &Json) -> String {
        let _ = options;
        self.label().to_owned()
    }
    /// Columns the operation reads besides [`Inputs::columns`] and [`Inputs::x`], also of
    /// other sheets (a fit: every column of the fitted plots, such as an X column from another
    /// sheet), as keys of the dependency graph. A record in auto mode runs again when one of
    /// them, or the row filter of its sheet, changes. Default: none.
    fn watched(&self, project: &Project, inputs: &Inputs, options: &Json) -> Vec<ColKey> {
        let _ = (project, inputs, options);
        Vec::new()
    }
    /// [`compute`](Self::compute) with a progress handle, for a background job: operations
    /// with long loops override it to report progress and stop when cancelled.
    fn compute_with(
        &self,
        project: &Project,
        inputs: &Inputs,
        options: &Json,
        progress: &crate::jobs::Progress,
    ) -> OpResult<Output> {
        progress.check()?;
        self.compute(project, inputs, options)
    }
    /// [`compute_with`](Self::compute_with) honouring [`Inputs::range`]: the rows outside it
    /// are masked in a copy of the input sheet first. Callers use this instead of `compute`.
    fn compute_in_range(
        &self,
        project: &Project,
        inputs: &Inputs,
        options: &Json,
        progress: &crate::jobs::Progress,
    ) -> OpResult<Output> {
        match inputs.restricted(project)? {
            Some(p) => self.compute_with(&p, inputs, options, progress),
            None => self.compute_with(project, inputs, options, progress),
        }
    }
    /// The result for `inputs` with `options`, without changing the project. Options missing
    /// from `options` take their default.
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output>;
}

/// All operations.
pub static OPERATIONS: &[&dyn Operation] = &[
    &SmoothOp,
    &FilterOp,
    &DifferentiateOp,
    &IntegrateOp,
    &NormalizeOp,
    &InterpolateOp,
    &FitOp,
    &EvaluateFitOp,
    &PeaksOp(crate::PeakOp::Baseline),
    &PeaksOp(crate::PeakOp::Find),
    &PeaksOp(crate::PeakOp::Integrate),
    &PeaksOp(crate::PeakOp::Fit),
    &DiffractionOp(XrdStep::PeakTable),
    &DiffractionOp(XrdStep::StripKa2),
    &DiffractionOp(XrdStep::SizeStrain),
    &DiffractionOp(XrdStep::Lattice),
    &DiffractionOp(XrdStep::Rocking),
    &DiffractionOp(XrdStep::ReferenceLines),
    &DiffractionOp(XrdStep::Series),
    &pole::PoleCorrectOp,
    &AutocorrelationOp,
    &ArimaOp,
    &ExpSmoothingOp,
    &DecompositionOp,
    &UnitRootOp,
    &GridXyzOp,
    &ReshapeSheetOp,
    &SignalAnalysisOp(crate::SignalOp::Fft),
    &SignalAnalysisOp(crate::SignalOp::Psd),
    &SignalAnalysisOp(crate::SignalOp::Correlate),
    &SignalAnalysisOp(crate::SignalOp::Convolve),
    &SignalAnalysisOp(crate::SignalOp::Snr),
    &TimeFrequencyOp(crate::SignalOp::Spectrogram),
    &TimeFrequencyOp(crate::SignalOp::Cwt),
    &TimeFrequencyOp(crate::SignalOp::WaveletDenoise),
    &TimeFrequencyOp(crate::SignalOp::Hilbert),
    &TimeFrequencyOp(crate::SignalOp::LombScargle),
    &DescribeOp,
    &StatTestOp(crate::StatTest::TTestOne),
    &StatTestOp(crate::StatTest::TTestTwo),
    &StatTestOp(crate::StatTest::TTestPaired),
    &StatTestOp(crate::StatTest::ZTestOne),
    &StatTestOp(crate::StatTest::ZTestTwo),
    &StatTestOp(crate::StatTest::FTest),
    &StatTestOp(crate::StatTest::ChiSquareVariance),
    &StatTestOp(crate::StatTest::Levene),
    &StatTestOp(crate::StatTest::Bartlett),
    &StatTestOp(crate::StatTest::Binomial),
    &StatTestOp(crate::StatTest::ProportionOne),
    &StatTestOp(crate::StatTest::ProportionTwo),
    &StatTestOp(crate::StatTest::PoissonOne),
    &StatTestOp(crate::StatTest::PoissonTwo),
    &StatTestOp(crate::StatTest::AnovaOneWay),
    &StatTestOp(crate::StatTest::AnovaTwoWay),
    &StatTestOp(crate::StatTest::AnovaRepeated),
    &StatTestOp(crate::StatTest::WilcoxonSignedRank),
    &StatTestOp(crate::StatTest::MannWhitney),
    &StatTestOp(crate::StatTest::KruskalWallis),
    &StatTestOp(crate::StatTest::Friedman),
    &StatTestOp(crate::StatTest::KsTwo),
    &StatTestOp(crate::StatTest::SignTest),
    &StatTestOp(crate::StatTest::MedianTest),
    &StatTestOp(crate::StatTest::Correlation),
    &StatTestOp(crate::StatTest::PartialCorrelation),
    &StatTestOp(crate::StatTest::Normality),
    &StatTestOp(crate::StatTest::Outliers),
    &StatTestOp(crate::StatTest::CrossTab),
    &StatTestOp(crate::StatTest::Pca),
    &StatTestOp(crate::StatTest::KMeans),
    &StatTestOp(crate::StatTest::HierarchicalCluster),
    &StatTestOp(crate::StatTest::Lda),
    &StatTestOp(crate::StatTest::Roc),
    &StatTestOp(crate::StatTest::RocCompare),
    &StatTestOp(crate::StatTest::KaplanMeier),
    &QualityOp(crate::StatTest::XbarR),
    &QualityOp(crate::StatTest::XbarS),
    &QualityOp(crate::StatTest::IndividualsMr),
    &QualityOp(crate::StatTest::PChart),
    &QualityOp(crate::StatTest::NpChart),
    &QualityOp(crate::StatTest::CChart),
    &QualityOp(crate::StatTest::UChart),
    &QualityOp(crate::StatTest::Capability),
];

/// The operation with id `id`.
pub fn operation(id: &str) -> OpResult<&'static dyn Operation> {
    OPERATIONS
        .iter()
        .copied()
        .find(|o| o.id() == id)
        .ok_or_else(|| {
            let ids: Vec<&str> = OPERATIONS.iter().map(|o| o.id()).collect();
            format!("Unknown operation '{id}'. Operations: {}.", ids.join(", "))
        })
}

/// `options` read into `T`: missing options take their default, unknown ones are refused.
pub(crate) fn read_options<T: Default + Serialize + for<'de> Deserialize<'de>>(
    options: &Json,
) -> OpResult<T> {
    let mut full = serde_json::to_value(T::default()).map_err(|e| e.to_string())?;
    match options {
        Json::Null => {}
        Json::Object(given) => {
            let known = full.as_object_mut().expect("options are an object");
            for (k, v) in given {
                if !known.contains_key(k) {
                    let keys: Vec<&String> = known.keys().collect();
                    return Err(format!(
                        "Unknown option '{k}'. Options: {}.",
                        keys.iter()
                            .map(|k| k.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                known.insert(k.clone(), v.clone());
            }
        }
        v => return Err(format!("Options must be an object, got {v}.")),
    }
    serde_json::from_value(full).map_err(|e| format!("Invalid option: {e}."))
}

/// The schema of options type `T` (its [`Inspect`] description).
pub(crate) fn schema_of<T: Schema>() -> TypeSchema {
    T::schema()
}

impl Session {
    /// The result of operation `op` on `inputs` with `options`, without changing anything (a
    /// preview).
    pub fn preview_operation(&self, op: &str, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        operation(op)?.compute_in_range(&self.project, inputs, options, &Default::default())
    }

    /// Runs operation `op` on `inputs` with `options`: the new columns go after the first
    /// input column, and a record of how they were made is kept (mode auto). One undo step.
    pub fn run_operation(
        &mut self,
        op: &str,
        inputs: Inputs,
        options: Json,
    ) -> OpResult<OpOutcome> {
        let output = operation(op)?.compute_in_range(
            &self.project,
            &inputs,
            &options,
            &Default::default(),
        )?;
        self.apply_output(op, inputs, options, output)
    }

    /// Runs operation `op` as a background job (see [`crate::jobs`]): computed on a thread,
    /// applied by [`Session::poll_jobs`] as [`run_operation`](Self::run_operation) would, unless
    /// the input sheet changed meanwhile.
    pub fn spawn_operation(
        &mut self,
        op: &str,
        inputs: Inputs,
        options: Json,
    ) -> OpResult<crate::jobs::JobId> {
        let operation = operation(op)?;
        let docs = self.operation_job_inputs(op, &inputs, &options)?;
        let label = operation.undo_label(&options);
        let op = op.to_owned();
        Ok(self.spawn_job(
            label,
            crate::jobs::JobKind::Run,
            &docs,
            move |p, progress| {
                let output = operation.compute_in_range(p, &inputs, &options, progress)?;
                Ok(Box::new(move |s: &mut Session| {
                    s.apply_output(&op, inputs, options, output)
                        .map(|o| o.message)
                }) as crate::jobs::Apply)
            },
        ))
    }

    /// Adds `output` of operation `op` (computed from `inputs` with `options`) to the project
    /// with its record, one undo step.
    pub(crate) fn apply_output(
        &mut self,
        op: &str,
        inputs: Inputs,
        options: Json,
        mut output: Output,
    ) -> OpResult<OpOutcome> {
        let operation = operation(op)?;
        let (_, cols, _) = inputs.resolve(&self.project)?;
        let append = operation.append_columns(&options);
        let book = operation.new_book(&options);
        let label = operation.undo_label(&options);
        let options = operation.recorded_options(options, &mut output);
        self.transact(&label, None, move |s| {
            let sheet = s.project.sheet_pos(inputs.sheet).expect("resolved above");
            let at = if append {
                s.project.workbooks[sheet].columns.len()
            } else {
                cols[0] + 1
            };
            let mut names = Vec::new();
            let mut placed = Vec::new();
            for (k, mut column) in output.columns.into_iter().enumerate() {
                let wb = &s.project.workbooks[sheet];
                let short = (0..)
                    .map(novaplot_io::csv::short_name)
                    .find(|n| wb.column(n).is_none())
                    .expect("infinite names");
                column.meta.short_name = short.clone();
                s.project.workbooks[sheet].columns.insert(at + k, column);
                names.push(short);
                placed.push(at + k);
            }
            let new_sheets = match book {
                Some(prefix) => s.add_output_book(prefix, output.sheets),
                None => s.add_output_sheets(sheet, output.sheets),
            };
            let sheet = s.project.sheet_pos(inputs.sheet).expect("still there");
            let output_sheets = new_sheets
                .iter()
                .map(|&i| s.project.workbooks[i].doc.id)
                .collect();
            s.project.operations.push(OperationRecord {
                op: op.to_owned(),
                options,
                inputs,
                outputs: names,
                output_sheets,
                mode: Mode::Auto,
            });
            let numbers: Vec<String> = placed.iter().map(|c| (c + 1).to_string()).collect();
            let outcome = OpOutcome {
                sheet,
                sheets: new_sheets,
                columns: placed,
                record: s.project.operations.len() - 1,
                message: output.message.replace("{columns}", &numbers.join(", ")),
                warnings: output.warnings,
            };
            let options = s.project.operations[outcome.record].options.clone();
            operation.after_apply(s, &outcome, &options)?;
            Ok(outcome)
        })
    }

    /// Runs record `record` again with its options (after its data changed, or to update a
    /// manual record): its columns get the new values in place, so plots and formulas of the
    /// result keep working. One undo step.
    pub fn rerun(&mut self, record: usize) -> OpResult<OpOutcome> {
        let r = self.record(record)?.clone();
        self.rerun_with(record, r.options)
    }

    /// Runs record `record` again with other options, replacing its result in place. One undo
    /// step; the record keeps the new options.
    pub fn rerun_with(&mut self, record: usize, options: Json) -> OpResult<OpOutcome> {
        let r = self.record(record)?.clone();
        let out = operation(&r.op)?.compute_in_range(
            &self.project,
            &r.inputs,
            &options,
            &Default::default(),
        )?;
        self.apply_rerun(record, options, out)
    }

    fn apply_rerun(&mut self, record: usize, options: Json, out: Output) -> OpResult<OpOutcome> {
        let label = operation(&self.record(record)?.op)?.undo_label(&options);
        self.transact(&label, None, |s| {
            let (sheet, columns, out) = write_record_output(&mut s.project, record, options, out)?;
            let mut changed: Vec<ColKey> = {
                let wb = &s.project.workbooks[sheet];
                columns
                    .iter()
                    .map(|&c| ColKey::new(&wb.name, &wb.columns[c].meta.short_name))
                    .collect()
            };
            changed.extend(s.output_sheet_keys(record));
            s.recalc_changed(&changed);
            let numbers: Vec<String> = columns.iter().map(|c| (c + 1).to_string()).collect();
            let sheets = s.project.operations[record]
                .output_sheets
                .iter()
                .filter_map(|&id| s.project.sheet_pos(id))
                .collect();
            Ok(OpOutcome {
                sheet,
                sheets,
                columns,
                record,
                message: out.message.replace("{columns}", &numbers.join(", ")),
                warnings: out.warnings,
            })
        })
    }

    /// Runs the operation of record `record`, with its options, on other inputs: a new result
    /// with its own record (the original stays). One undo step.
    pub fn repeat_on(&mut self, record: usize, inputs: Inputs) -> OpResult<OpOutcome> {
        let r = self.record(record)?.clone();
        self.run_operation(&r.op, inputs, r.options)
    }

    /// Sets when record `record` runs again. One undo step.
    pub fn set_record_mode(&mut self, record: usize, mode: Mode) -> OpResult {
        self.record(record)?;
        self.transact("Recalculation mode", None, |s| {
            s.project.operations[record].mode = mode;
            Ok(format!("The result is now recalculated: {}.", mode.id()))
        })
    }

    /// The records whose result is in sheet `sheet` (indices into [`Project::operations`]).
    pub fn records_of_sheet(&self, sheet: usize) -> Vec<usize> {
        let Some(id) = self.project.workbooks.get(sheet).map(|w| w.doc.id) else {
            return Vec::new();
        };
        (0..self.project.operations.len())
            .filter(|&i| self.project.operations[i].inputs.sheet == id)
            .collect()
    }

    /// The record that made column `column` of sheet `sheet` (or the whole sheet, as
    /// gridding does), if any.
    pub fn record_of_column(&self, sheet: usize, column: usize) -> Option<usize> {
        let wb = self.project.workbooks.get(sheet)?;
        let name = &wb.columns.get(column)?.meta.short_name;
        self.project.operations.iter().position(|r| {
            r.inputs.sheet == wb.doc.id && r.outputs.contains(name)
                || r.output_sheets.contains(&wb.doc.id)
        })
    }

    /// Adds `sheets` as a new workbook named `prefix` and the first free number (`Fit1`) at
    /// the end of the project: the first is its first sheet, the others follow, each keeping
    /// its sheet name (numbered if taken). Returns their indices.
    fn add_output_book(&mut self, prefix: &str, sheets: Vec<Workbook>) -> Vec<usize> {
        let book = crate::project::unique_name(
            prefix,
            self.project.workbooks.iter().map(|w| w.book_name()),
        );
        let mut taken: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for mut new in sheets {
            let name = crate::sheets::unique_sheet_name(new.sheet_name(), &taken);
            if out.is_empty() {
                new.name.clone_from(&book);
                new.sheet.clone_from(&name);
            } else {
                new.name = crate::sheet_address(&book, &name);
                new.sheet = String::new();
            }
            taken.push(name);
            new.doc = Default::default();
            self.project.workbooks.push(new);
            out.push(self.project.workbooks.len() - 1);
        }
        self.project.assign_ids();
        out
    }

    /// Adds `sheets` to the workbook of sheet `sheet`, after its last sheet, each named
    /// uniquely in that workbook. Returns their indices.
    fn add_output_sheets(&mut self, sheet: usize, sheets: Vec<Workbook>) -> Vec<usize> {
        let mut out = Vec::new();
        for mut new in sheets {
            let own = self.project.sheets_of(sheet);
            let book = self.project.workbooks[sheet].book_name().to_owned();
            let taken: Vec<String> = own
                .iter()
                .map(|&i| self.project.workbooks[i].sheet_name().to_owned())
                .collect();
            let name = crate::sheets::unique_sheet_name(new.sheet_name(), &taken);
            new.name = crate::sheet_address(&book, &name);
            new.sheet = String::new();
            new.doc = Default::default();
            let at = own
                .iter()
                .max()
                .map_or(self.project.workbooks.len(), |m| m + 1);
            self.project.workbooks.insert(at, new);
            for o in &mut out {
                if *o >= at {
                    *o += 1;
                }
            }
            out.push(at);
        }
        // Ids now, so the record can refer to them.
        self.project.assign_ids();
        out
    }

    /// The columns of the sheets record `record` made, as keys of the formula graph: they
    /// change when the record runs again, so records reading them run again too.
    fn output_sheet_keys(&self, record: usize) -> Vec<ColKey> {
        let Some(r) = self.project.operations.get(record) else {
            return Vec::new();
        };
        r.output_sheets
            .iter()
            .filter_map(|&id| self.project.sheet(id))
            .flat_map(|wb| {
                wb.columns
                    .iter()
                    .map(|c| ColKey::new(&wb.name, &c.meta.short_name))
            })
            .collect()
    }

    fn record(&self, record: usize) -> OpResult<&OperationRecord> {
        self.project.operations.get(record).ok_or_else(|| {
            format!(
                "There is no operation record {record} (the project has {}).",
                self.project.operations.len()
            )
        })
    }

    /// Recalculates what depends on the columns `changed`: column formulas, and the records in
    /// auto mode that read one of them (whose results may feed further formulas and records),
    /// all through the one dependency graph of [`crate::formulas`]. Call it where a cell edit
    /// used to call the formula recalculation alone. A record that fails keeps its old values
    /// and is reported in [`Recalc::failed`].
    pub(crate) fn recalc_changed(&mut self, changed: &[ColKey]) -> Recalc {
        self.formulas.recalculate(&mut self.project, changed)
    }
}

/// Replaces a record's columns and sheets with its computed output and saves the options.
fn write_record_output(
    project: &mut Project,
    record: usize,
    options: Json,
    mut out: Output,
) -> OpResult<(usize, Vec<usize>, Output)> {
    let r = project
        .operations
        .get(record)
        .ok_or_else(|| format!("There is no operation record {record}."))?
        .clone();
    let op = operation(&r.op)?;
    let sheet = project
        .sheet_pos(r.inputs.sheet)
        .ok_or("The sheet of this result no longer exists.")?;
    if out.columns.len() != r.outputs.len() || out.sheets.len() != r.output_sheets.len() {
        return Err(format!(
            "The operation now makes {} columns and {} sheets instead of {} and {}; run it anew instead.",
            out.columns.len(),
            out.sheets.len(),
            r.outputs.len(),
            r.output_sheets.len()
        ));
    }
    let mut placed = Vec::new();
    for (name, new) in r.outputs.iter().zip(&out.columns) {
        let wb = &mut project.workbooks[sheet];
        let c = wb
            .columns
            .iter()
            .position(|c| &c.meta.short_name == name)
            .ok_or_else(|| format!("The result column {name} no longer exists."))?;
        let meta = wb.columns[c].meta.clone();
        let mut col = new.clone();
        col.meta = novaplot_data::ColumnMeta {
            comments: new.meta.comments.clone(),
            ..meta
        };
        wb.columns[c] = col;
        placed.push(c);
    }
    let options = op.recorded_options(options, &mut out);
    // Sheets: new columns and information, same name and id (plots of them keep working).
    for (&id, new) in r.output_sheets.iter().zip(&out.sheets) {
        if let Some(i) = project.sheet_pos(id) {
            let mut new = new.clone();
            op.keep_on_rerun(&project.workbooks[i], &mut new);
            let wb = &mut project.workbooks[i];
            wb.columns = new.columns;
            wb.metadata = new.metadata;
        }
    }
    project.operations[record].options = options;
    op.after_rerun(project, &r);
    Ok((sheet, placed, out))
}

/// Runs record `record` again for the dependency graph and returns its result columns in the
/// input sheet, or why it failed (it then keeps its old values).
pub(crate) fn run_record(project: &mut Project, record: usize) -> OpResult<Vec<ColKey>> {
    let r = project
        .operations
        .get(record)
        .ok_or_else(|| format!("There is no operation record {record}."))?;
    let out =
        operation(&r.op)?.compute_in_range(project, &r.inputs, &r.options, &Default::default())?;
    let (sheet, cols, _) = write_record_output(project, record, r.options.clone(), out)?;
    let wb = &project.workbooks[sheet];
    Ok(cols
        .into_iter()
        .map(|c| ColKey::new(&wb.name, &wb.columns[c].meta.short_name))
        .collect())
}

/// What record `r` reads, as nodes of the dependency graph: its input columns (also those of
/// other sheets, [`Operation::watched`]) and the sheets (by name) whose row filter it honours.
pub(crate) fn record_inputs(project: &Project, r: &OperationRecord) -> (Vec<ColKey>, Vec<String>) {
    let mut columns = r.inputs.keys(project);
    if let Ok(op) = operation(&r.op) {
        for key in op.watched(project, &r.inputs, &r.options) {
            if !columns.contains(&key) {
                columns.push(key);
            }
        }
    }
    let mut sheets: Vec<String> = project
        .sheet(r.inputs.sheet)
        .map(|wb| wb.name.clone())
        .into_iter()
        .collect();
    for key in &columns {
        if !sheets.contains(&key.book) && project.workbooks.iter().any(|w| w.name == key.book) {
            sheets.push(key.book.clone());
        }
    }
    (columns, sheets)
}

/// The result columns of record `r` in its input sheet, as keys of the dependency graph.
pub(crate) fn record_column_keys(project: &Project, r: &OperationRecord) -> Vec<ColKey> {
    let Some(wb) = project.sheet(r.inputs.sheet) else {
        return Vec::new();
    };
    r.outputs.iter().map(|o| ColKey::new(&wb.name, o)).collect()
}

/// Every column record `r` made: its result columns and the columns of its result sheets.
pub(crate) fn record_output_keys(project: &Project, r: &OperationRecord) -> Vec<ColKey> {
    let mut keys = record_column_keys(project, r);
    for wb in r.output_sheets.iter().filter_map(|&id| project.sheet(id)) {
        keys.extend(
            wb.columns
                .iter()
                .map(|c| ColKey::new(&wb.name, &c.meta.short_name)),
        );
    }
    keys
}

impl Project {
    /// Drops records whose sheet is gone or none of whose result columns and sheets exist any
    /// more (the user deleted the result), and result columns and sheets that were deleted. Called after every
    /// operation.
    pub(crate) fn prune_operations(&mut self) {
        if self.operations.iter().all(|r| {
            self.sheet(r.inputs.sheet).is_some_and(|sheet| {
                (!r.outputs.is_empty() || !r.output_sheets.is_empty())
                    && r.outputs.iter().all(|name| sheet.column(name).is_some())
                    && r.output_sheets.iter().all(|&id| self.sheet(id).is_some())
            })
        }) {
            return;
        }
        let mut ops = std::mem::take(&mut self.operations);
        ops.retain_mut(|r| {
            let Some(wb) = self.sheet(r.inputs.sheet) else {
                return false;
            };
            r.outputs.retain(|o| wb.column(o).is_some());
            r.output_sheets.retain(|&id| self.sheet(id).is_some());
            !r.outputs.is_empty() || !r.output_sheets.is_empty()
        });
        self.operations = ops;
    }
}

#[cfg(test)]
mod tests;
