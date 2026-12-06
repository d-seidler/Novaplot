//! The time–frequency analyses as operations (QOL-08a): spectrogram (`signal.spectrogram`),
//! continuous wavelet transform (`signal.cwt`), wavelet denoising (`signal.wavelet_denoise`),
//! Hilbert transform (`signal.hilbert`) and the Lomb–Scargle periodogram
//! (`signal.lomb_scargle`), one operation each with its own options type. The computation is
//! [`crate::tf_ops`]'s.
//!
//! Only the rows that count take part: rows left out by the row filter, and rows whose signal or
//! X value is masked, are dropped before the transform (the rows that remain must still be
//! evenly spaced). New columns (denoised signal, envelope, …) are placed back on the rows they
//! came from; the dropped rows stay empty. The graphs are drawn by [`Operation::after_apply`],
//! so [`Session::run_signal`] and the operation pane give the same result.
//!
//! The option names are those of [`SignalOptions::set`], which checks them. Records made
//! before the port stored the options of every signal analysis; the keys a time–frequency
//! analysis does not use are ignored when such a record is read.

use std::borrow::Cow;

use novaplot_analysis::signal::{PsdScaling, ThresholdKind, Window};
use novaplot_core::props::{PropKind, TypeSchema};
use novaplot_data::Column;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::signal::{Values, signal_output};
use super::{Inputs, OpOutcome, Operation, Output, SignalAnalysisOptions, read_options, schema_of};
use crate::jobs::Progress;
use crate::signal_ops::{SignalOp, SignalOptions};
use crate::stats_ops::x_column;
use crate::{CwtKind, OpResult, Project, Session, Workbook};

/// Window of the spectrogram segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    /// No taper.
    Rectangular,
    /// Hann (raised cosine).
    Hann,
    /// Hamming.
    Hamming,
    /// Blackman.
    Blackman,
    /// Four-term Blackman–Harris.
    BlackmanHarris,
    /// Flat top (accurate amplitudes).
    FlatTop,
    /// Bartlett (triangle).
    Bartlett,
    /// Welch (parabola).
    Welch,
}

novaplot_core::choice_enum!(WindowKind {
    Rectangular => ("rectangular", "Rectangular"),
    Hann => ("hann", "Hann"),
    Hamming => ("hamming", "Hamming"),
    Blackman => ("blackman", "Blackman"),
    BlackmanHarris => ("blackman_harris", "Blackman–Harris"),
    FlatTop => ("flat_top", "Flat top"),
    Bartlett => ("bartlett", "Bartlett"),
    Welch => ("welch", "Welch"),
});

impl WindowKind {
    /// The kind of window `w` (Hann for a parametric one).
    fn of(w: Window) -> Self {
        let id = crate::signal_ops::window_id(w);
        Self::ALL
            .iter()
            .copied()
            .find(|k| k.key() == id)
            .unwrap_or(Self::Hann)
    }
}

/// Scaling of the spectrogram power.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingKind {
    /// Power spectral density (power per frequency).
    Density,
    /// Power spectrum (power per bin).
    Spectrum,
}

novaplot_core::choice_enum!(ScalingKind {
    Density => ("density", "Density (PSD)"),
    Spectrum => ("spectrum", "Spectrum (power)"),
});

/// Mother wavelet of the continuous wavelet transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotherWavelet {
    /// Complex Morlet wavelet, ω₀ = 6.
    Morlet,
    /// Complex Paul wavelet of order 4.
    Paul,
    /// Mexican hat (second derivative of a Gaussian).
    MexicanHat,
}

novaplot_core::choice_enum!(MotherWavelet {
    Morlet => ("morlet", "Morlet (ω0 = 6)"),
    Paul => ("paul", "Paul (m = 4)"),
    MexicanHat => ("mexican_hat", "Mexican hat"),
});

impl MotherWavelet {
    fn of(w: CwtKind) -> Self {
        match w {
            CwtKind::Morlet => Self::Morlet,
            CwtKind::Paul => Self::Paul,
            CwtKind::MexicanHat => Self::MexicanHat,
        }
    }
}

/// Thresholding rule of the wavelet denoising.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdRule {
    /// Shrink the coefficients towards zero by the threshold.
    Soft,
    /// Set the coefficients below the threshold to zero.
    Hard,
}

novaplot_core::choice_enum!(ThresholdRule {
    Soft => ("soft", "Soft"),
    Hard => ("hard", "Hard"),
});

/// `v` as an option value (`i64::MAX` if it does not fit).
fn int(v: usize) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// `v` as option text: empty for none.
fn opt(v: Option<f64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

/// Options of the spectrogram (`signal.spectrogram`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StftOptions {
    /// Window of the segments.
    pub window: WindowKind,
    /// Points per segment (0: automatic).
    pub segment: i64,
    /// Points shared by consecutive segments (`None`: an eighth of a segment).
    pub overlap: Option<f64>,
    /// Power spectral density or power spectrum.
    pub scaling: ScalingKind,
    /// Power in decibels.
    pub db: bool,
}

impl Default for StftOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(StftOptions, "Spectrogram", "Options of the spectrogram (short-time Fourier transform).", {
    essentials ["window", "segment", "overlap", "scaling", "db"]
    props {
        window: "Window", "Window each segment is multiplied with before its spectrum is taken.", section = Data;
        segment: "Segment length", "Points per segment; 0: automatic (256, at most the data length). Short segments resolve time, long ones frequency.", kind = PropKind::Int { min: 0, max: 10_000_000 }, section = Data;
        overlap: "Overlap", "Points shared by consecutive segments; empty: an eighth of a segment.", section = Data;
        scaling: "Scaling", "Power spectral density (power per frequency) or power spectrum (power per bin).", section = Data;
        db: "Decibels", "Power in decibels, 10·log10, floored 120 dB below the largest.", section = Data;
    }
    children {}
    lists {}
});

impl StftOptions {
    fn from_signal(o: &SignalOptions) -> Self {
        Self {
            window: WindowKind::of(o.window),
            segment: int(o.segment.unwrap_or(0)),
            overlap: o.overlap.map(|v| v as f64),
            scaling: match o.psd_scaling {
                PsdScaling::Spectrum => ScalingKind::Spectrum,
                _ => ScalingKind::Density,
            },
            db: o.db,
        }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("window", self.window.key().into()),
            ("segment", self.segment.to_string()),
            ("overlap", opt(self.overlap)),
            ("scaling", self.scaling.key().into()),
            ("db", self.db.to_string()),
        ]
    }
}

/// Options of the continuous wavelet transform (`signal.cwt`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaveletTransformOptions {
    /// Mother wavelet.
    pub wavelet: MotherWavelet,
    /// Smallest period in X units (`None`: two samples).
    pub period_min: Option<f64>,
    /// Largest period in X units (`None`: the record length).
    pub period_max: Option<f64>,
    /// Test the power against AR(1) red noise.
    pub significance: bool,
}

impl Default for WaveletTransformOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(WaveletTransformOptions, "Wavelet transform", "Options of the continuous wavelet transform (Torrence & Compo).", {
    essentials ["wavelet", "period_min", "period_max", "significance"]
    props {
        wavelet: "Wavelet", "Mother wavelet: Morlet resolves frequency well, Paul resolves time well, the Mexican hat is real.", section = Data;
        period_min: "Min. period", "Smallest period in X units; empty: two samples.", section = Data;
        period_max: "Max. period", "Largest period in X units; empty: the record length.", section = Data;
        significance: "Significance", "Test the power against AR(1) red noise and draw the 95 % contour.", section = Data;
    }
    children {}
    lists {}
});

impl WaveletTransformOptions {
    fn from_signal(o: &SignalOptions) -> Self {
        Self {
            wavelet: MotherWavelet::of(o.wavelet),
            period_min: o.period_min,
            period_max: o.period_max,
            significance: o.significance,
        }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("wavelet", self.wavelet.key().into()),
            ("period_min", opt(self.period_min)),
            ("period_max", opt(self.period_max)),
            ("significance", self.significance.to_string()),
        ]
    }
}

/// Options of the wavelet denoising (`signal.wavelet_denoise`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DenoiseOptions {
    /// Order N of the Daubechies wavelet `dbN`.
    pub wavelet_order: i64,
    /// Decomposition level (0: the largest useful level).
    pub level: i64,
    /// Soft or hard thresholding.
    pub threshold: ThresholdRule,
    /// Plot the signal with its denoised version in a new graph.
    pub plot: bool,
}

impl Default for DenoiseOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(DenoiseOptions, "Wavelet denoise", "Options of the wavelet denoising (discrete wavelet transform, universal threshold).", {
    essentials ["wavelet_order", "level", "threshold", "plot"]
    props {
        wavelet_order: "Daubechies order", "Order N of the Daubechies wavelet dbN (1 = Haar).", kind = PropKind::Int { min: 1, max: novaplot_analysis::signal::MAX_DAUBECHIES_ORDER as i64 }, section = Data;
        level: "Level", "Decomposition level; 0: the largest useful level.", kind = PropKind::Int { min: 0, max: 30 }, section = Data;
        threshold: "Threshold", "Soft (shrink the details by the threshold) or hard (set the details below it to zero) thresholding.", section = Data;
        plot: "Plot", "Plot the signal with its denoised version in a new graph when the result is made.", section = Data;
    }
    children {}
    lists {}
});

impl DenoiseOptions {
    fn from_signal(o: &SignalOptions) -> Self {
        Self {
            wavelet_order: int(o.wavelet_order),
            level: int(o.level.unwrap_or(0)),
            threshold: match o.threshold {
                ThresholdKind::Hard => ThresholdRule::Hard,
                _ => ThresholdRule::Soft,
            },
            plot: o.plot,
        }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("wavelet_order", self.wavelet_order.to_string()),
            ("level", self.level.to_string()),
            ("threshold", self.threshold.key().into()),
            ("plot", self.plot.to_string()),
        ]
    }
}

/// Options of the Hilbert transform (`signal.hilbert`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HilbertOptions {
    /// Plot the signal with its envelope in a new graph.
    pub plot: bool,
}

impl Default for HilbertOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(HilbertOptions, "Hilbert transform", "Options of the envelope and instantaneous frequency (Hilbert transform).", {
    essentials ["plot"]
    props {
        plot: "Plot", "Plot the signal with its envelope in a new graph when the result is made.", section = Data;
    }
    children {}
    lists {}
});

impl HilbertOptions {
    fn from_signal(o: &SignalOptions) -> Self {
        Self { plot: o.plot }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![("plot", self.plot.to_string())]
    }
}

/// Options of the Lomb–Scargle periodogram (`signal.lomb_scargle`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeriodogramOptions {
    /// Lowest frequency (`None`: 1 / record length).
    pub f_min: Option<f64>,
    /// Highest frequency (`None`: the average Nyquist frequency).
    pub f_max: Option<f64>,
    /// Number of frequencies.
    pub n_freq: i64,
    /// Plot the periodogram in a new graph.
    pub plot: bool,
}

impl Default for PeriodogramOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(PeriodogramOptions, "Lomb–Scargle periodogram", "Options of the Lomb–Scargle periodogram of unevenly sampled data.", {
    essentials ["f_min", "f_max", "n_freq", "plot"]
    props {
        f_min: "Min. frequency", "Lowest frequency; empty: 1 / record length.", section = Data;
        f_max: "Max. frequency", "Highest frequency; empty: the average Nyquist frequency N / 2T.", section = Data;
        n_freq: "Frequencies", "Number of evenly spaced frequencies between the min. and max. frequency (2–100 000). More resolve narrow peaks better and take longer.", kind = PropKind::Int { min: 2, max: 100_000 }, section = Data;
        plot: "Plot", "Plot the periodogram in a new graph when the result is made.", section = Data;
    }
    children {}
    lists {}
});

impl PeriodogramOptions {
    fn from_signal(o: &SignalOptions) -> Self {
        Self {
            f_min: o.f_min,
            f_max: o.f_max,
            n_freq: int(o.n_freq),
            plot: o.plot,
        }
    }

    fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("f_min", opt(self.f_min)),
            ("f_max", opt(self.f_max)),
            ("n_freq", self.n_freq.to_string()),
            ("plot", self.plot.to_string()),
        ]
    }
}

/// One time–frequency analysis of [`SignalOp`] (spectrogram, CWT, wavelet denoising, Hilbert
/// transform or Lomb–Scargle periodogram) as an operation.
pub struct TimeFrequencyOp(pub SignalOp);

impl TimeFrequencyOp {
    /// The options of the analysis in `o`, as JSON.
    fn options_of(&self, o: &SignalOptions) -> OpResult<Json> {
        let v = match self.0 {
            SignalOp::Spectrogram => serde_json::to_value(StftOptions::from_signal(o)),
            SignalOp::Cwt => serde_json::to_value(WaveletTransformOptions::from_signal(o)),
            SignalOp::WaveletDenoise => serde_json::to_value(DenoiseOptions::from_signal(o)),
            SignalOp::Hilbert => serde_json::to_value(HilbertOptions::from_signal(o)),
            _ => serde_json::to_value(PeriodogramOptions::from_signal(o)),
        };
        v.map_err(|e| e.to_string())
    }

    /// `options` read and checked as [`SignalOptions`]. Keys of the signal analyses this one
    /// does not use (stored by records made before the port) are ignored.
    fn signal_options(&self, options: &Json) -> OpResult<SignalOptions> {
        let mut options = options.clone();
        if let Json::Object(given) = &mut options {
            let own = self.default_options();
            let legacy = serde_json::to_value(SignalAnalysisOptions::default())
                .map_err(|e| e.to_string())?;
            given.retain(|k, _| own.get(k).is_some() || legacy.get(k).is_none());
        }
        let pairs = match self.0 {
            SignalOp::Spectrogram => read_options::<StftOptions>(&options)?.pairs(),
            SignalOp::Cwt => read_options::<WaveletTransformOptions>(&options)?.pairs(),
            SignalOp::WaveletDenoise => read_options::<DenoiseOptions>(&options)?.pairs(),
            SignalOp::Hilbert => read_options::<HilbertOptions>(&options)?.pairs(),
            _ => read_options::<PeriodogramOptions>(&options)?.pairs(),
        };
        let mut o = SignalOptions::default();
        for (key, text) in pairs {
            o.set(key, &text)?;
        }
        Ok(o)
    }
}

impl Operation for TimeFrequencyOp {
    fn id(&self) -> &'static str {
        match self.0 {
            SignalOp::Spectrogram => "signal.spectrogram",
            SignalOp::Cwt => "signal.cwt",
            SignalOp::WaveletDenoise => "signal.wavelet_denoise",
            SignalOp::Hilbert => "signal.hilbert",
            _ => "signal.lomb_scargle",
        }
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn description(&self) -> &'static str {
        match self.0 {
            SignalOp::Spectrogram => {
                "Spectrogram (short-time Fourier transform) of a signal column as a long-format sheet and a heatmap."
            }
            SignalOp::Cwt => {
                "Continuous wavelet transform of a signal column: wavelet power over time and period as a sheet and a heatmap with the cone of influence."
            }
            SignalOp::WaveletDenoise => {
                "Denoise a signal column with the discrete wavelet transform and thresholding, into a new column after it."
            }
            SignalOp::Hilbert => {
                "Envelope, phase and instantaneous frequency of a signal column (Hilbert transform), into new columns after it."
            }
            _ => {
                "Lomb–Scargle periodogram of unevenly sampled data with the false-alarm probability of the highest peak, in a new sheet."
            }
        }
    }
    fn default_options(&self) -> Json {
        self.options_of(&SignalOptions::default())
            .expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        match self.0 {
            SignalOp::Spectrogram => schema_of::<StftOptions>(),
            SignalOp::Cwt => schema_of::<WaveletTransformOptions>(),
            SignalOp::WaveletDenoise => schema_of::<DenoiseOptions>(),
            SignalOp::Hilbert => schema_of::<HilbertOptions>(),
            _ => schema_of::<PeriodogramOptions>(),
        }
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let plot = self.signal_options(options)?.plot;
        let inputs = session.project.operations[outcome.record].inputs.clone();
        session
            .draw_signal(self.0, &inputs, outcome, plot)
            .map(|_| ())
    }
    fn compute_with(
        &self,
        project: &Project,
        inputs: &Inputs,
        options: &Json,
        progress: &Progress,
    ) -> OpResult<Output> {
        let o = self.signal_options(options)?;
        Ok(compute(project, self.0, inputs, &o, progress)?.0)
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        self.compute_with(project, inputs, options, &Progress::new())
    }
}

/// The rows of `wb` that count for a transform of column `y` (X column `x`, else the
/// designated one): `wb` itself if all do, else a copy of `wb` with only those rows and their
/// indices in `wb`. A row does not count if the row filter leaves it out or the signal or its X
/// value is masked.
pub(crate) fn counted_rows(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
) -> (Cow<'_, Workbook>, Option<Vec<usize>>) {
    let keep = wb.kept_rows();
    let checked: Vec<&Column> = [Some(y), x.or_else(|| x_column(wb, y))]
        .into_iter()
        .flatten()
        .filter_map(|c| wb.columns.get(c))
        .collect();
    let counts = |r: usize| {
        keep.as_ref()
            .is_none_or(|k| k.get(r).copied().unwrap_or(true))
            && !checked.iter().any(|c| c.is_masked(r))
    };
    let n = wb.rows();
    if (0..n).all(counts) {
        return (Cow::Borrowed(wb), None);
    }
    let rows: Vec<usize> = (0..n).filter(|&r| counts(r)).collect();
    let columns = wb
        .columns
        .iter()
        .map(|c| c.take(&rows[..rows.partition_point(|&r| r < c.len())]))
        .collect();
    let copy = Workbook {
        name: wb.name.clone(),
        columns,
        metadata: Vec::new(),
        sheet: wb.sheet.clone(),
        doc: wb.doc.clone(),
        view: Default::default(),
    };
    (Cow::Owned(copy), Some(rows))
}

/// `column` (one value per counted row) with its values back on the rows `rows` they came
/// from; the other rows are empty.
fn spread(column: Column, rows: &[usize]) -> Column {
    let v = column.analysis_values();
    let len = rows.get(v.len().wrapping_sub(1)).map_or(0, |&r| r + 1);
    let mut full = vec![f64::NAN; len];
    for (&r, x) in rows.iter().zip(v) {
        full[r] = x;
    }
    Column::from_f64(full).with_meta(column.meta)
}

/// The result of time–frequency analysis `op` on the counted rows of `inputs` with `o`, the
/// key results by name and the conclusion. Reports progress to `progress` and stops when it is
/// cancelled.
fn compute(
    project: &Project,
    op: SignalOp,
    inputs: &Inputs,
    o: &SignalOptions,
    progress: &Progress,
) -> OpResult<(Output, Values, String)> {
    progress.check()?;
    progress.set_text(op.label());
    let (wb, cols, x) = inputs.resolve(project)?;
    let (counted, rows) = counted_rows(wb, cols[0], x);
    let mut r = crate::tf_ops::compute_time_frequency(&counted, op, cols[0], x, o, progress)?;
    progress.check()?;
    if let Some(rows) = rows {
        r.columns = r.columns.into_iter().map(|c| spread(c, &rows)).collect();
    }
    progress.set(1.0);
    signal_output(project, op, inputs, r)
}

impl Session {
    /// Runs time–frequency analysis `op` on `inputs` with `o` as its operation, one undo step:
    /// as [`Session::run_operation`] does, but also returns the key results by name and the
    /// conclusion (computed once).
    pub(crate) fn run_tf_operation(
        &mut self,
        op: SignalOp,
        inputs: Inputs,
        o: &SignalOptions,
    ) -> OpResult<(OpOutcome, Values, String)> {
        let operation = TimeFrequencyOp(op);
        let options = operation.options_of(o)?;
        // What runs is what is recorded.
        let o = operation.signal_options(&options)?;
        let (output, values, conclusion) =
            compute(&self.project, op, &inputs, &o, &Progress::new())?;
        let out = self.apply_output(operation.id(), inputs, options, output)?;
        Ok((out, values, conclusion))
    }
}
