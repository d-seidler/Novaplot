//! The signal analyses besides the filters, one operation each: amplitude spectrum
//! (`signal.fft`), power spectral density (`signal.psd`), correlation (`signal.correlate`),
//! convolution (`signal.convolve`) and SNR and THD (`signal.snr`). The time–frequency analyses
//! (spectrogram, wavelets, Hilbert transform, Lomb–Scargle) have their own operations in
//! [`super::tf`].
//!
//! The inputs are the signal column (and the second signal of a cross-correlation or
//! convolution). Each makes a result sheet (`FFT1`, `PSD1`, …). The graph of the result is drawn by
//! [`Operation::after_apply`], so the old entry point ([`Session::run_signal`]) and the
//! operation pane give the same result.

use novaplot_analysis::signal::{Detrend, Window};
use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::tf::TimeFrequencyOp;
use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::signal_ops::{
    CONVOLVE_MODE_CHOICES, CONVOLVE_MODES, CWT_WAVELET_CHOICES, PSD_SCALING_CHOICES, PSD_SCALINGS,
    SignalOp, SignalOptions, SignalResult, THRESHOLD_CHOICES, THRESHOLDS, XCORR_SCALE_CHOICES,
    XCORR_SCALES, choice_id, compute_signal, detrend_key, window_id, window_key, window_of,
};
use crate::{OpResult, Project, Session, empty_workbook, sheet_address};

/// Options of the signal operations ([`SignalAnalysisOp`]): the non-filter part of
/// [`SignalOptions`], under the keys of [`SignalOptions::set`]. Each operation uses some of
/// them ([`SignalOp::options`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignalAnalysisOptions {
    /// Parameter-free window applied before the transform.
    #[serde(with = "window_key")]
    pub window: Window,
    /// Trend removed before the transform.
    #[serde(with = "detrend_key")]
    pub detrend: Detrend,
    /// Segment length in points (0: automatic).
    pub segment: i64,
    /// Normalisation of the correlation: `none`, `biased`, `unbiased` or `coefficient`.
    pub scale: String,
    /// Largest |lag| of the correlation in samples (0: all).
    pub max_lag: i64,
    /// Subtract the means before correlating.
    pub remove_mean: bool,
    /// Part of the convolution kept: `full`, `same` or `valid`.
    pub mode: String,
    /// Harmonics counted by THD.
    pub harmonics: i64,
    /// Points shared by consecutive spectrogram segments (`None`: an eighth of a segment).
    pub overlap: Option<f64>,
    /// Spectrogram scaling: `density` or `spectrum`.
    pub scaling: String,
    /// Spectrogram power in decibels.
    pub db: bool,
    /// Mother wavelet of the CWT: `morlet`, `paul` or `mexican_hat`.
    pub wavelet: String,
    /// Smallest CWT period (`None`: two samples).
    pub period_min: Option<f64>,
    /// Largest CWT period (`None`: the record length).
    pub period_max: Option<f64>,
    /// Test the CWT power against red noise.
    pub significance: bool,
    /// Order N of the Daubechies wavelet `dbN` of the denoising.
    pub wavelet_order: i64,
    /// Decomposition level of the denoising (0: the largest useful level).
    pub level: i64,
    /// Thresholding of the denoising: `soft` or `hard`.
    pub threshold: String,
    /// Lowest Lomb–Scargle frequency (`None`: 1 / record length).
    pub f_min: Option<f64>,
    /// Highest Lomb–Scargle frequency (`None`: the average Nyquist frequency).
    pub f_max: Option<f64>,
    /// Number of Lomb–Scargle frequencies.
    pub n_freq: i64,
    /// Plot the result in a new graph when it is made.
    pub plot: bool,
}

impl Default for SignalAnalysisOptions {
    fn default() -> Self {
        Self::from_signal(&SignalOptions::default())
    }
}

novaplot_core::inspectable!(SignalAnalysisOptions, "Signal analysis", "Options of the signal analyses: spectra, correlation, convolution, SNR, spectrogram, wavelets, Hilbert transform and Lomb–Scargle periodogram.", {
    essentials ["window", "detrend", "segment", "scale"]
    props {
        window: "Window", "Window of the spectrum, PSD segments and SNR spectrum. A taper reduces leakage between frequency bins. Hann is a good default, flat top reads amplitudes most accurately, and rectangular leaves the samples unchanged.", section = Data;
        detrend: "Detrend", "Trend removed before the transform: none, the mean or a straight line (the PSD removes at least the mean).", section = Data;
        segment: "Segment length", "Points per segment of the Welch PSD and the spectrogram; 0: automatic (256, at most the data length).", kind = novaplot_core::props::PropKind::Int { min: 0, max: 10_000_000 }, section = Data;
        scale: "Normalisation", "Normalisation of the correlation: raw sums, divided by N (biased) or by N − |lag| (unbiased), or the coefficient (1 at lag 0 for an auto-correlation).", kind = PropKind::Choice(XCORR_SCALE_CHOICES), section = Data;
        max_lag: "Max. lag", "Largest lag of the correlation in samples; 0: all.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 10_000_000 }, section = Advanced;
        remove_mean: "Remove mean", "Subtract the means before correlating (covariance).", section = Advanced;
        mode: "Mode", "Part of the full convolution that is kept: full, same (as long as the signal) or valid (no zero padding).", kind = PropKind::Choice(CONVOLVE_MODE_CHOICES), section = Advanced;
        harmonics: "Harmonics", "Harmonics of the tone counted by THD and left out of the SNR noise.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 100 }, section = Advanced;
        overlap: "Overlap", "Points shared by consecutive spectrogram segments; empty: an eighth of a segment.", section = Advanced;
        scaling: "Scaling", "Spectrogram as power spectral density (density) or power spectrum (spectrum).", kind = PropKind::Choice(PSD_SCALING_CHOICES), section = Advanced;
        db: "Decibels", "Write the spectrogram power in decibels, 10·log₁₀(power), instead of linear units. Spectrogram only; decibels show weak and strong components in one colour scale.", section = Advanced;
        wavelet: "Wavelet", "Mother wavelet of the continuous wavelet transform: Morlet, Paul or Mexican hat.", kind = PropKind::Choice(CWT_WAVELET_CHOICES), section = Advanced;
        period_min: "Min. period", "Smallest period of the wavelet transform in X units; empty: two samples.", section = Advanced;
        period_max: "Max. period", "Largest period of the wavelet transform in X units; empty: the record length.", section = Advanced;
        significance: "Significance", "Test the wavelet power against AR(1) red noise and draw the 95 % contour.", section = Advanced;
        wavelet_order: "Daubechies order", "Order N of the Daubechies wavelet dbN of the denoising (1 = Haar).", kind = novaplot_core::props::PropKind::Int { min: 1, max: novaplot_analysis::signal::MAX_DAUBECHIES_ORDER as i64 }, section = Advanced;
        level: "Level", "Decomposition level of the denoising; 0: the largest useful level.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 30 }, section = Advanced;
        threshold: "Threshold", "Soft or hard thresholding of the wavelet coefficients.", kind = PropKind::Choice(THRESHOLD_CHOICES), section = Advanced;
        f_min: "Min. frequency", "Lowest frequency of the Lomb–Scargle periodogram; empty: 1 / record length.", section = Advanced;
        f_max: "Max. frequency", "Highest frequency of the Lomb–Scargle periodogram; empty: the average Nyquist frequency N / 2T.", section = Advanced;
        n_freq: "Frequencies", "Number of evenly spaced frequencies of the Lomb–Scargle periodogram between the min. and max. frequency.", kind = novaplot_core::props::PropKind::Int { min: 2, max: 100_000 }, section = Advanced;
        plot: "Plot", "Plot the result in a new graph when it is made (the spectrogram and the wavelet transform always are).", section = Advanced;
    }
    children {}
    lists {}
});

impl SignalAnalysisOptions {
    /// The options of `o` (without the filter options).
    pub fn from_signal(o: &SignalOptions) -> Self {
        let int = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
        Self {
            window: o.window,
            detrend: o.detrend,
            segment: int(o.segment.unwrap_or(0)),
            scale: choice_id(&o.scale, &XCORR_SCALES).into(),
            max_lag: int(o.max_lag.unwrap_or(0)),
            remove_mean: o.remove_mean,
            mode: choice_id(&o.mode, &CONVOLVE_MODES).into(),
            harmonics: int(o.harmonics),
            overlap: o.overlap.map(|v| v as f64),
            scaling: choice_id(&o.psd_scaling, &PSD_SCALINGS).into(),
            db: o.db,
            wavelet: choice_id(&o.wavelet, &crate::CWT_WAVELETS).into(),
            period_min: o.period_min,
            period_max: o.period_max,
            significance: o.significance,
            wavelet_order: int(o.wavelet_order),
            level: int(o.level.unwrap_or(0)),
            threshold: choice_id(&o.threshold, &THRESHOLDS).into(),
            f_min: o.f_min,
            f_max: o.f_max,
            n_freq: int(o.n_freq),
            plot: o.plot,
        }
    }

    /// The options as [`SignalOptions`] (checked as [`SignalOptions::set`] checks them).
    pub fn to_signal(&self) -> OpResult<SignalOptions> {
        let opt = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        let mut o = SignalOptions {
            window: window_of(window_id(self.window))?,
            detrend: self.detrend,
            ..SignalOptions::default()
        };
        for (key, text) in [
            ("segment", self.segment.to_string()),
            ("scale", self.scale.clone()),
            ("max_lag", self.max_lag.to_string()),
            ("remove_mean", self.remove_mean.to_string()),
            ("mode", self.mode.clone()),
            ("harmonics", self.harmonics.to_string()),
            ("overlap", opt(self.overlap)),
            ("scaling", self.scaling.clone()),
            ("db", self.db.to_string()),
            ("wavelet", self.wavelet.clone()),
            ("period_min", opt(self.period_min)),
            ("period_max", opt(self.period_max)),
            ("significance", self.significance.to_string()),
            ("wavelet_order", self.wavelet_order.to_string()),
            ("level", self.level.to_string()),
            ("threshold", self.threshold.clone()),
            ("f_min", opt(self.f_min)),
            ("f_max", opt(self.f_max)),
            ("n_freq", self.n_freq.to_string()),
            ("plot", self.plot.to_string()),
        ] {
            o.set(key, &text)?;
        }
        Ok(o)
    }
}

/// One signal analysis of [`SignalOp`] (not a filter: those are `signal.filter`) as an
/// operation.
pub struct SignalAnalysisOp(pub SignalOp);

impl Operation for SignalAnalysisOp {
    fn id(&self) -> &'static str {
        match self.0 {
            SignalOp::Fft => "signal.fft",
            SignalOp::Psd => "signal.psd",
            SignalOp::Correlate => "signal.correlate",
            SignalOp::Convolve => "signal.convolve",
            SignalOp::Snr => "signal.snr",
            SignalOp::FftFilter | SignalOp::IirFilter | SignalOp::FirFilter => "signal.filter",
            op => TimeFrequencyOp(op).id(),
        }
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn description(&self) -> &'static str {
        match self.0 {
            SignalOp::Fft => {
                "One-sided amplitude spectrum of a signal column (windowed FFT) with phase and power, in a new sheet. X must be evenly spaced."
            }
            SignalOp::Psd => {
                "Power spectral density of a signal column by Welch's method, in a new sheet. X must be evenly spaced."
            }
            SignalOp::Correlate => {
                "Auto-correlation of a signal column, or cross-correlation of two columns, in a new sheet."
            }
            SignalOp::Convolve => "Convolution of two signal columns, in a new sheet.",
            SignalOp::Snr => {
                "Signal-to-noise ratio and total harmonic distortion of the dominant tone of a signal column, in a report sheet."
            }
            op if op.is_time_frequency() => TimeFrequencyOp(op).description(),
            _ => "Filter a signal column.",
        }
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(SignalAnalysisOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<SignalAnalysisOptions>()
    }
    fn option_relevant(&self, _options: &Json, key: &str) -> bool {
        self.0.options().contains(&key)
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let plot = read_options::<SignalAnalysisOptions>(options)?.plot;
        let inputs = session.project.operations[outcome.record].inputs.clone();
        session
            .draw_signal(self.0, &inputs, outcome, plot)
            .map(|_| ())
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let o = read_options::<SignalAnalysisOptions>(options)?.to_signal()?;
        Ok(compute(project, self.0, inputs, &o)?.0)
    }
}

impl SignalOp {
    /// The signal analysis whose operation has id `id` (`signal.fft`, …; not `signal.filter`).
    pub fn of_operation(id: &str) -> Option<SignalOp> {
        SignalOp::ALL
            .into_iter()
            .find(|&o| !o.is_filter() && SignalAnalysisOp(o).id() == id)
    }
}

/// Key results of a signal analysis by name (`snr_db`, `peak_lag`, …).
pub(super) type Values = Vec<(String, f64)>;

/// The result of signal analysis `op` on `inputs` with `o`, the key results by name and the
/// conclusion.
fn compute(
    project: &Project,
    op: SignalOp,
    inputs: &Inputs,
    o: &SignalOptions,
) -> OpResult<(Output, Values, String)> {
    let (wb, cols, x) = inputs.resolve(project)?;
    let y2 = cols.get(1).copied().filter(|_| op.takes_second());
    op.check_second(wb, cols[0], y2)?;
    let r = compute_signal(wb, op, cols[0], y2, x, o)?;
    signal_output(project, op, inputs, r)
}

/// What signal analysis `op` computed on `inputs` (`r`) as the output of its operation: the
/// result sheet `<prefix>N` or the new columns, the key results by name and the conclusion.
pub(super) fn signal_output(
    project: &Project,
    op: SignalOp,
    inputs: &Inputs,
    r: SignalResult,
) -> OpResult<(Output, Values, String)> {
    let (wb, cols, _) = inputs.resolve(project)?;
    let src = format!("{}!{}", wb.name, wb.columns[cols[0]].meta.short_name);
    let label = op.label();
    if r.sheet.is_empty() {
        let message = format!(
            "{label} of {src}: {}; {} column(s) inserted at {}.",
            r.conclusion,
            r.columns.len(),
            cols[0] + 2
        );
        let output = Output {
            columns: r.columns,
            sheets: Vec::new(),
            message,
            warnings: Vec::new(),
        };
        return Ok((output, r.values, r.conclusion));
    }
    // `<prefix>N` with the first free N, as the result sheets were always named.
    let pos = project
        .sheet_pos(inputs.sheet)
        .expect("the sheet was resolved");
    let taken: Vec<String> = project
        .sheets_of(pos)
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let name = (1..)
        .map(|k| format!("{}{k}", op.sheet_prefix()))
        .find(|s| !taken.contains(s))
        .expect("a free name");
    let mut sheet = empty_workbook(&sheet_address(wb.book_name(), &name));
    sheet.columns = r.sheet;
    sheet.metadata = r.metadata;
    let mut message = format!("{label} of {src}.");
    if !r.conclusion.is_empty() {
        message.push(' ');
        message.push_str(&r.conclusion);
    }
    let output = Output {
        columns: Vec::new(),
        sheets: vec![sheet],
        message,
        warnings: Vec::new(),
    };
    Ok((output, r.values, r.conclusion))
}

impl Session {
    /// Runs signal analysis `op` (not a filter) on `inputs` with `o` as its operation, one
    /// undo step: as [`Session::run_operation`] does, but also returns the key results by name
    /// and the conclusion (computed once).
    pub(crate) fn run_signal_operation(
        &mut self,
        op: SignalOp,
        inputs: Inputs,
        o: &SignalOptions,
    ) -> OpResult<(OpOutcome, Values, String)> {
        if op.is_time_frequency() {
            return self.run_tf_operation(op, inputs, o);
        }
        let operation = SignalAnalysisOp(op);
        let options = serde_json::to_value(SignalAnalysisOptions::from_signal(o))
            .map_err(|e| e.to_string())?;
        // What runs is what is recorded.
        let o = read_options::<SignalAnalysisOptions>(&options)?.to_signal()?;
        let (output, values, conclusion) = compute(&self.project, op, &inputs, &o)?;
        let out = self.apply_output(operation.id(), inputs, options, output)?;
        Ok((out, values, conclusion))
    }
}
