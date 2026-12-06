//! Signal processing on worksheet columns (WP-318, SIG-02/03/07): amplitude spectrum (FFT),
//! power spectral density (Welch), FFT/IIR/FIR filters, auto/cross correlation, convolution,
//! and SNR/THD.
//!
//! [`Session::run_signal`] runs one [`SignalOp`] described by a [`SignalSpec`] as one undo
//! step. Spectra, correlations and convolutions go to a new sheet of the source workbook
//! (`FFT1`, `PSD1`, `Corr1`, `Conv1`) with an X column (frequency, lag or sample), optionally
//! plotted in a new graph (spectra on a logarithmic Y axis); filters insert the filtered
//! column right after the source column; SNR/THD writes a report sheet (`SNR1`).
//!
//! # Data
//!
//! The signal is a Y column; its X column is the given one, else the nearest X column to its
//! left, else the row number (sampling interval 1). The X values must be evenly spaced and
//! increasing; frequencies are in cycles per X unit (Hz for seconds). Trailing empty cells
//! are ignored; a missing or masked value inside the signal is an error, since the FFT cannot
//! skip points.

use std::fmt;

use novaplot_analysis::signal::{
    Band, ConvolveMethod, ConvolveMode, Detrend, FftFilterOptions, FftFilterShape, FiltFiltOptions,
    IirKind, PowerScaling, PsdScaling, SignalBand, SignalError, SnrOptions, SpectrumOptions,
    ThresholdKind, WelchOptions, Window, XcorrOptions, XcorrScale, convolve, filtfilt, firwin,
    iirfilter, lfilter, snr, sosfilt, sosfiltfilt, spectrum, thd, welch, xcorr,
};
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Plot, PlotKind, Scale};

use crate::stat_tests::{ReportTable, tables_to_columns};
use crate::stats_ops::x_column;
use crate::{OpResult, PlotRequest, PlotSelection, PlotTarget, Session, Workbook, XAssign};

/// One signal-processing operation of the Analysis › Signal menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignalOp {
    /// One-sided amplitude spectrum with phase and power (windowed FFT).
    Fft,
    /// Power spectral density by Welch's method.
    Psd,
    /// Low/high/band pass or band stop in the frequency domain.
    FftFilter,
    /// IIR filter (Butterworth, Chebyshev, elliptic, Bessel), zero phase or causal.
    IirFilter,
    /// FIR filter designed by the window method, zero phase or causal.
    FirFilter,
    /// Auto-correlation (one column) or cross-correlation (two columns).
    Correlate,
    /// Convolution of two columns.
    Convolve,
    /// Signal-to-noise ratio and total harmonic distortion of a test tone.
    Snr,
    /// Spectrogram (short-time Fourier transform) as a heatmap.
    Spectrogram,
    /// Continuous wavelet transform: wavelet power over time and period.
    Cwt,
    /// Wavelet denoising (discrete wavelet transform with thresholding).
    WaveletDenoise,
    /// Envelope, phase and instantaneous frequency (Hilbert transform).
    Hilbert,
    /// Lomb–Scargle periodogram of unevenly sampled data.
    LombScargle,
}

impl SignalOp {
    /// All operations in menu order.
    pub const ALL: [SignalOp; 13] = [
        SignalOp::Fft,
        SignalOp::Psd,
        SignalOp::FftFilter,
        SignalOp::IirFilter,
        SignalOp::FirFilter,
        SignalOp::Correlate,
        SignalOp::Convolve,
        SignalOp::Snr,
        SignalOp::Spectrogram,
        SignalOp::Cwt,
        SignalOp::WaveletDenoise,
        SignalOp::Hilbert,
        SignalOp::LombScargle,
    ];

    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            SignalOp::Fft => "fft",
            SignalOp::Psd => "psd",
            SignalOp::FftFilter => "fft_filter",
            SignalOp::IirFilter => "iir_filter",
            SignalOp::FirFilter => "fir_filter",
            SignalOp::Correlate => "correlate",
            SignalOp::Convolve => "convolve",
            SignalOp::Snr => "snr",
            SignalOp::Spectrogram => "spectrogram",
            SignalOp::Cwt => "cwt",
            SignalOp::WaveletDenoise => "wavelet_denoise",
            SignalOp::Hilbert => "hilbert",
            SignalOp::LombScargle => "lomb_scargle",
        }
    }

    /// The operation with the given [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<SignalOp> {
        Self::ALL.into_iter().find(|o| o.id() == id.trim())
    }

    /// Name shown in the dialog and as the undo label.
    pub fn label(self) -> &'static str {
        match self {
            SignalOp::Fft => "FFT amplitude spectrum",
            SignalOp::Psd => "Power spectral density (Welch)",
            SignalOp::FftFilter => "FFT filter",
            SignalOp::IirFilter => "IIR filter",
            SignalOp::FirFilter => "FIR filter",
            SignalOp::Correlate => "Correlation",
            SignalOp::Convolve => "Convolution",
            SignalOp::Snr => "SNR and THD",
            SignalOp::Spectrogram => "Spectrogram (STFT)",
            SignalOp::Cwt => "Wavelet transform (CWT)",
            SignalOp::WaveletDenoise => "Wavelet denoise (DWT)",
            SignalOp::Hilbert => "Envelope and instantaneous frequency",
            SignalOp::LombScargle => "Lomb–Scargle periodogram",
        }
    }

    /// The options of [`SignalOptions`] the operation uses (keys of [`SignalOptions::set`]).
    pub fn options(self) -> &'static [&'static str] {
        match self {
            SignalOp::Fft => &["window", "detrend", "plot"],
            SignalOp::Psd => &["window", "detrend", "segment", "plot"],
            SignalOp::FftFilter => &["band", "cutoff", "cutoff2", "order"],
            SignalOp::IirFilter => &[
                "band",
                "cutoff",
                "cutoff2",
                "design",
                "order",
                "ripple_db",
                "attenuation_db",
                "zero_phase",
            ],
            SignalOp::FirFilter => &["band", "cutoff", "cutoff2", "taps", "window", "zero_phase"],
            SignalOp::Correlate => &["scale", "max_lag", "remove_mean", "plot"],
            SignalOp::Convolve => &["mode", "plot"],
            SignalOp::Snr => &["window", "harmonics"],
            SignalOp::Spectrogram => &["window", "segment", "overlap", "scaling", "db"],
            SignalOp::Cwt => &["wavelet", "period_min", "period_max", "significance"],
            SignalOp::WaveletDenoise => &["wavelet_order", "level", "threshold", "plot"],
            SignalOp::Hilbert => &["plot"],
            SignalOp::LombScargle => &["f_min", "f_max", "n_freq", "plot"],
        }
    }

    /// Whether the operation reads a second signal column (the second input column).
    pub fn takes_second(self) -> bool {
        matches!(self, SignalOp::Correlate | SignalOp::Convolve)
    }

    /// Whether the operation cannot run without a second signal column.
    pub fn needs_second(self) -> bool {
        self == SignalOp::Convolve
    }

    /// Checks the second signal `y2` of operation `self` on signal `y` of `wb`: given when
    /// the operation needs one, a Y column with numbers that is not the X column. Operations
    /// that take no second signal ignore it.
    pub fn check_second(self, wb: &Workbook, y: usize, y2: Option<usize>) -> OpResult<()> {
        if !self.takes_second() {
            return Ok(());
        }
        let label = self.label();
        let Some(c) = y2 else {
            if self.needs_second() {
                return Err(format!(
                    "{label} needs a second column: choose it as Second signal."
                ));
            }
            return Ok(());
        };
        let column = col(wb, c)?;
        let name = &column.meta.short_name;
        if column.meta.role == ColumnRole::X || x_column(wb, y) == Some(c) {
            return Err(format!(
                "Column {name} is the X column; choose a Y column as Second signal for {}.",
                label.to_lowercase()
            ));
        }
        signal_values(wb, c).map(|_| ())
    }

    /// Whether the operation is one of the time–frequency tools (see `tf_ops`).
    pub fn is_time_frequency(self) -> bool {
        matches!(
            self,
            SignalOp::Spectrogram
                | SignalOp::Cwt
                | SignalOp::WaveletDenoise
                | SignalOp::Hilbert
                | SignalOp::LombScargle
        )
    }

    /// The guide example whose dataset suits the operation, with the signal column.
    pub fn example(self) -> Option<(&'static str, usize)> {
        Some(match self {
            SignalOp::Spectrogram => ("spectrogram", 1),
            SignalOp::Cwt => ("wavelet-transform", 1),
            SignalOp::WaveletDenoise | SignalOp::Hilbert => ("wavelet-denoise", 1),
            _ => return None,
        })
    }

    /// Whether the operation filters a column (the result is a new column, not a sheet).
    pub fn is_filter(self) -> bool {
        matches!(
            self,
            SignalOp::FftFilter | SignalOp::IirFilter | SignalOp::FirFilter
        )
    }

    /// Prefix of the result sheet (`FFT` → `FFT1`); empty for filters.
    pub(crate) fn sheet_prefix(self) -> &'static str {
        match self {
            SignalOp::Fft => "FFT",
            SignalOp::Psd => "PSD",
            SignalOp::Correlate => "Corr",
            SignalOp::Convolve => "Conv",
            SignalOp::Snr => "SNR",
            SignalOp::Spectrogram => "STFT",
            SignalOp::Cwt => "CWT",
            SignalOp::LombScargle => "LombScargle",
            _ => "",
        }
    }
}

impl fmt::Display for SignalOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// The windows offered in the dialog and to MCP: (id, window).
pub const WINDOWS: [(&str, Window); 8] = Window::NAMED;

/// The id of `w` in [`WINDOWS`] (`"window"` for a parametric one).
pub fn window_id(w: Window) -> &'static str {
    w.key().unwrap_or("window")
}

/// The trends removed before a transform: (id, trend).
pub(crate) const DETRENDS: [(&str, Detrend); 3] = [
    ("none", Detrend::None),
    ("mean", Detrend::Mean),
    ("linear", Detrend::Linear),
];

/// The normalisations of the correlation: (id, scale).
pub(crate) const XCORR_SCALES: [(&str, XcorrScale); 4] = [
    ("none", XcorrScale::None),
    ("biased", XcorrScale::Biased),
    ("unbiased", XcorrScale::Unbiased),
    ("coefficient", XcorrScale::Coefficient),
];

/// The parts of the full convolution: (id, mode).
pub(crate) const CONVOLVE_MODES: [(&str, ConvolveMode); 3] = [
    ("full", ConvolveMode::Full),
    ("same", ConvolveMode::Same),
    ("valid", ConvolveMode::Valid),
];

/// The spectrogram scalings: (id, scaling).
pub(crate) const PSD_SCALINGS: [(&str, PsdScaling); 2] = [
    ("density", PsdScaling::Density),
    ("spectrum", PsdScaling::Spectrum),
];

/// The thresholding rules of the wavelet denoising: (id, rule).
pub(crate) const THRESHOLDS: [(&str, ThresholdKind); 2] =
    [("soft", ThresholdKind::Soft), ("hard", ThresholdKind::Hard)];

/// The windows as the form and the "Made by" box show them: (key of [`WINDOWS`], label).
pub const WINDOW_CHOICES: &[(&str, &str)] = Window::CHOICES;

/// The normalisations of the correlation: (key, label).
pub const XCORR_SCALE_CHOICES: &[(&str, &str)] = &[
    ("none", "None (raw sums)"),
    ("biased", "Biased (÷ N)"),
    ("unbiased", "Unbiased (÷ N − |lag|)"),
    ("coefficient", "Coefficient (−1 … 1)"),
];

/// The parts of the full convolution: (key, label).
pub const CONVOLVE_MODE_CHOICES: &[(&str, &str)] = &[
    ("full", "Full"),
    ("same", "Same (signal length)"),
    ("valid", "Valid (full overlap)"),
];

/// The spectrogram scalings: (key, label).
pub const PSD_SCALING_CHOICES: &[(&str, &str)] = &[
    ("density", "Density (per Hz)"),
    ("spectrum", "Spectrum (per bin)"),
];

/// The thresholding rules of the wavelet denoising: (key, label).
pub const THRESHOLD_CHOICES: &[(&str, &str)] = &[("soft", "Soft"), ("hard", "Hard")];

/// The mother wavelets of the continuous wavelet transform: (key, label).
pub const CWT_WAVELET_CHOICES: &[(&str, &str)] = &[
    ("morlet", "Morlet"),
    ("paul", "Paul"),
    ("mexican_hat", "Mexican hat"),
];

/// The pass bands of a filter: (key of [`BandKind::id`], label).
pub const BAND_CHOICES: &[(&str, &str)] = &[
    ("lowpass", "Low-pass"),
    ("highpass", "High-pass"),
    ("bandpass", "Band-pass"),
    ("bandstop", "Band-stop"),
];

/// The IIR families: (key of [`IirDesign::id`], label).
pub const IIR_DESIGN_CHOICES: &[(&str, &str)] = &[
    ("butterworth", "Butterworth"),
    ("chebyshev1", "Chebyshev I"),
    ("chebyshev2", "Chebyshev II"),
    ("elliptic", "Elliptic"),
    ("bessel", "Bessel"),
];

/// The window with key `id` of [`WINDOWS`]. Any other name, such as a user-defined window,
/// is refused with the windows there are: the options store a window by its key only.
pub(crate) fn window_of(id: &str) -> OpResult<Window> {
    Window::from_key(id.trim()).ok_or_else(|| {
        let names: Vec<String> = WINDOW_CHOICES
            .iter()
            .map(|(k, l)| format!("{l} ({k})"))
            .collect();
        format!(
            "Window '{id}' is not available. Choose one of: {}. User-defined windows (a list \
             of weights) are not supported.",
            names.join(", ")
        )
    })
}

/// Reads the persisted window key, using the same choices as the text API.
pub(crate) mod window_key {
    use super::{Window, window_id, window_of};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    /// Writes the stable key used by operation records.
    pub fn serialize<S: Serializer>(window: &Window, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(window_id(*window))
    }

    /// Reads the stable key, including whitespace accepted by the former text field.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Window, D::Error> {
        window_of(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Reads the persisted detrending key, using the same choices as the text API.
pub(crate) mod detrend_key {
    use super::{DETRENDS, Detrend, choice};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    /// Writes the stable key used by operation records.
    pub fn serialize<S: Serializer>(detrend: &Detrend, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(detrend.key())
    }

    /// Reads the stable key, including whitespace accepted by the former text field.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Detrend, D::Error> {
        choice("detrend", &String::deserialize(deserializer)?, &DETRENDS).map_err(D::Error::custom)
    }
}

/// The id of `v` in `choices` (the first id if it is not there).
pub(crate) fn choice_id<T: PartialEq>(v: &T, choices: &[(&'static str, T)]) -> &'static str {
    choices
        .iter()
        .find(|(_, x)| x == v)
        .map_or(choices[0].0, |(id, _)| id)
}

/// The kind of pass band of a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BandKind {
    /// Keep frequencies below the cut-off.
    #[default]
    Lowpass,
    /// Keep frequencies above the cut-off.
    Highpass,
    /// Keep frequencies between the two cut-offs.
    Bandpass,
    /// Remove frequencies between the two cut-offs.
    Bandstop,
}

impl BandKind {
    /// All kinds in menu order.
    pub const ALL: [BandKind; 4] = [
        BandKind::Lowpass,
        BandKind::Highpass,
        BandKind::Bandpass,
        BandKind::Bandstop,
    ];

    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            BandKind::Lowpass => "lowpass",
            BandKind::Highpass => "highpass",
            BandKind::Bandpass => "bandpass",
            BandKind::Bandstop => "bandstop",
        }
    }

    /// Name shown in the dialog and in the column name.
    pub fn label(self) -> &'static str {
        match self {
            BandKind::Lowpass => "low-pass",
            BandKind::Highpass => "high-pass",
            BandKind::Bandpass => "band-pass",
            BandKind::Bandstop => "band-stop",
        }
    }

    /// Whether the band has two cut-offs.
    pub fn two_edges(self) -> bool {
        matches!(self, BandKind::Bandpass | BandKind::Bandstop)
    }
}

/// The IIR filter family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IirDesign {
    /// Maximally flat pass band.
    #[default]
    Butterworth,
    /// Equiripple pass band (ripple in dB).
    Chebyshev1,
    /// Equiripple stop band (attenuation in dB).
    Chebyshev2,
    /// Equiripple pass and stop band, steepest.
    Elliptic,
    /// Maximally flat group delay.
    Bessel,
}

impl IirDesign {
    /// All designs in menu order.
    pub const ALL: [IirDesign; 5] = [
        IirDesign::Butterworth,
        IirDesign::Chebyshev1,
        IirDesign::Chebyshev2,
        IirDesign::Elliptic,
        IirDesign::Bessel,
    ];

    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            IirDesign::Butterworth => "butterworth",
            IirDesign::Chebyshev1 => "chebyshev1",
            IirDesign::Chebyshev2 => "chebyshev2",
            IirDesign::Elliptic => "elliptic",
            IirDesign::Bessel => "bessel",
        }
    }

    /// Name shown in the dialog.
    pub fn label(self) -> &'static str {
        match self {
            IirDesign::Butterworth => "Butterworth",
            IirDesign::Chebyshev1 => "Chebyshev I",
            IirDesign::Chebyshev2 => "Chebyshev II",
            IirDesign::Elliptic => "Elliptic",
            IirDesign::Bessel => "Bessel",
        }
    }
}

/// Options of the signal operations; each operation uses some ([`SignalOp::options`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SignalOptions {
    /// Window of the spectrum, PSD segments, SNR spectrum and FIR design (default Hann).
    pub window: Window,
    /// Trend removed before the transform (FFT, PSD).
    pub detrend: Detrend,
    /// Welch segment length in points (`None`: 256, at most the data length).
    pub segment: Option<usize>,
    /// Filter pass band.
    pub band: BandKind,
    /// Cut-off frequency (lower edge for band filters), in cycles per X unit.
    pub cutoff: f64,
    /// Upper edge of band filters.
    pub cutoff2: f64,
    /// IIR family.
    pub design: IirDesign,
    /// Filter order: IIR order; for the FFT filter 0 = ideal (brick wall), n ≥ 1 =
    /// Butterworth-shaped response of order n.
    pub order: usize,
    /// Pass-band ripple in dB (Chebyshev I, elliptic).
    pub ripple_db: f64,
    /// Stop-band attenuation in dB (Chebyshev II, elliptic).
    pub attenuation_db: f64,
    /// Run IIR/FIR filters forwards and backwards (no phase shift).
    pub zero_phase: bool,
    /// Number of FIR coefficients (odd for high-pass and band-stop).
    pub taps: usize,
    /// Normalisation of the correlation.
    pub scale: XcorrScale,
    /// Largest |lag| of the correlation in samples (`None`: all).
    pub max_lag: Option<usize>,
    /// Subtract the means before correlating (covariance).
    pub remove_mean: bool,
    /// Part of the full convolution that is kept.
    pub mode: ConvolveMode,
    /// Harmonics of the tone counted by THD and left out of the SNR noise.
    pub harmonics: usize,
    /// Also plot the result sheet in a new graph (spectra on a log Y axis).
    pub plot: bool,
    /// Points shared by consecutive spectrogram segments (`None`: an eighth of a segment).
    pub overlap: Option<usize>,
    /// Spectrogram scaling: power spectral density or power spectrum.
    pub psd_scaling: PsdScaling,
    /// Spectrogram power in decibels.
    pub db: bool,
    /// Mother wavelet of the continuous wavelet transform.
    pub wavelet: crate::CwtKind,
    /// Smallest CWT period in X units (`None`: two samples).
    pub period_min: Option<f64>,
    /// Largest CWT period in X units (`None`: the record length).
    pub period_max: Option<f64>,
    /// Test the CWT power against AR(1) red noise (95 % contour).
    pub significance: bool,
    /// Order N of the Daubechies wavelet `dbN` of the denoising (1 = Haar).
    pub wavelet_order: usize,
    /// Decomposition level of the denoising (`None`: the largest useful level).
    pub level: Option<usize>,
    /// Soft or hard thresholding of the denoising.
    pub threshold: ThresholdKind,
    /// Lowest Lomb–Scargle frequency (`None`: 1 / record length).
    pub f_min: Option<f64>,
    /// Highest Lomb–Scargle frequency (`None`: the average Nyquist frequency N / 2T).
    pub f_max: Option<f64>,
    /// Number of Lomb–Scargle frequencies.
    pub n_freq: usize,
}

impl Default for SignalOptions {
    fn default() -> Self {
        Self {
            window: Window::Hann,
            detrend: Detrend::None,
            segment: None,
            band: BandKind::Lowpass,
            cutoff: 1.0,
            cutoff2: 2.0,
            design: IirDesign::Butterworth,
            order: 4,
            ripple_db: 1.0,
            attenuation_db: 40.0,
            zero_phase: true,
            taps: 101,
            scale: XcorrScale::Coefficient,
            max_lag: None,
            remove_mean: true,
            mode: ConvolveMode::Full,
            harmonics: 6,
            plot: true,
            overlap: None,
            psd_scaling: PsdScaling::Density,
            db: true,
            wavelet: crate::CwtKind::Morlet,
            period_min: None,
            period_max: None,
            significance: true,
            wavelet_order: 4,
            level: None,
            threshold: ThresholdKind::Soft,
            f_min: None,
            f_max: None,
            n_freq: 1000,
        }
    }
}

/// An optional positive number: empty means none.
fn parse_opt_f64(key: &str, v: &str) -> OpResult<Option<f64>> {
    if v.trim().is_empty() {
        return Ok(None);
    }
    let x = parse_f64(key, v)?;
    if x <= 0.0 {
        return Err(format!("Option '{key}': {x} must be positive."));
    }
    Ok(Some(x))
}

fn parse_f64(key: &str, v: &str) -> OpResult<f64> {
    v.trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("Option '{key}': '{v}' is not a number."))
}

fn parse_usize(key: &str, v: &str) -> OpResult<usize> {
    v.trim()
        .parse::<usize>()
        .map_err(|_| format!("Option '{key}': '{v}' is not a whole number ≥ 0."))
}

fn parse_bool(key: &str, v: &str) -> OpResult<bool> {
    match v.trim() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("Option '{key}': '{v}' is not true or false.")),
    }
}

/// Parses `v` as one of `choices` (id, value) for option `key`.
fn choice<T: Copy>(key: &str, v: &str, choices: &[(&str, T)]) -> OpResult<T> {
    choices
        .iter()
        .find(|(id, _)| *id == v.trim())
        .map(|(_, t)| *t)
        .ok_or_else(|| {
            let ids: Vec<&str> = choices.iter().map(|(id, _)| *id).collect();
            format!("Option '{key}': '{v}' is not one of {}.", ids.join(", "))
        })
}

/// An optional count: empty or 0 means none.
fn parse_opt_usize(key: &str, v: &str) -> OpResult<Option<usize>> {
    if v.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(parse_usize(key, v)?).filter(|&n| n > 0))
}

impl SignalOptions {
    /// Sets option `key` from text (as MCP and scripts pass it). Keys: window
    /// (rectangular|hann|hamming|blackman|blackman_harris|flat_top|bartlett|welch), detrend
    /// (none|mean|linear), segment, band (lowpass|highpass|bandpass|bandstop), cutoff,
    /// cutoff2, design (butterworth|chebyshev1|chebyshev2|elliptic|bessel), order, ripple_db,
    /// attenuation_db, zero_phase, taps, scale (none|biased|unbiased|coefficient), max_lag,
    /// remove_mean, mode (full|same|valid), harmonics, plot.
    pub fn set(&mut self, key: &str, value: &str) -> OpResult<()> {
        match key {
            "window" => self.window = window_of(value)?,
            "detrend" => self.detrend = choice(key, value, &DETRENDS)?,
            "segment" => self.segment = parse_opt_usize(key, value)?,
            "band" => {
                let all = BandKind::ALL.map(|b| (b.id(), b));
                self.band = choice(key, value, &all)?;
            }
            "cutoff" => self.cutoff = parse_f64(key, value)?,
            "cutoff2" => self.cutoff2 = parse_f64(key, value)?,
            "design" => {
                let all = IirDesign::ALL.map(|d| (d.id(), d));
                self.design = choice(key, value, &all)?;
            }
            "order" => self.order = parse_usize(key, value)?,
            "ripple_db" => self.ripple_db = parse_f64(key, value)?,
            "attenuation_db" => self.attenuation_db = parse_f64(key, value)?,
            "zero_phase" => self.zero_phase = parse_bool(key, value)?,
            "taps" => self.taps = parse_usize(key, value)?,
            "scale" => self.scale = choice(key, value, &XCORR_SCALES)?,
            "max_lag" => self.max_lag = parse_opt_usize(key, value)?,
            "remove_mean" => self.remove_mean = parse_bool(key, value)?,
            "mode" => self.mode = choice(key, value, &CONVOLVE_MODES)?,
            "harmonics" => self.harmonics = parse_usize(key, value)?,
            "plot" => self.plot = parse_bool(key, value)?,
            "overlap" => {
                self.overlap = if value.trim().is_empty() {
                    None
                } else {
                    Some(parse_usize(key, value)?)
                }
            }
            "scaling" => self.psd_scaling = choice(key, value, &PSD_SCALINGS)?,
            "db" => self.db = parse_bool(key, value)?,
            "wavelet" => self.wavelet = choice(key, value, &crate::CWT_WAVELETS)?,
            "period_min" => self.period_min = parse_opt_f64(key, value)?,
            "period_max" => self.period_max = parse_opt_f64(key, value)?,
            "significance" => self.significance = parse_bool(key, value)?,
            "wavelet_order" => {
                let n = parse_usize(key, value)?;
                if !(1..=novaplot_analysis::signal::MAX_DAUBECHIES_ORDER).contains(&n) {
                    return Err(format!(
                        "Option '{key}': the Daubechies order must be 1 … {}, got {n}.",
                        novaplot_analysis::signal::MAX_DAUBECHIES_ORDER
                    ));
                }
                self.wavelet_order = n;
            }
            "level" => self.level = parse_opt_usize(key, value)?,
            "threshold" => self.threshold = choice(key, value, &THRESHOLDS)?,
            "f_min" => self.f_min = parse_opt_f64(key, value)?,
            "f_max" => self.f_max = parse_opt_f64(key, value)?,
            "n_freq" => {
                let n = parse_usize(key, value)?;
                if !(2..=100_000).contains(&n) {
                    return Err(format!("Option '{key}': must be 2 … 100000, got {n}."));
                }
                self.n_freq = n;
            }
            _ => {
                return Err(format!(
                    "Unknown option '{key}'. Options: window, detrend, segment, band, cutoff, \
                     cutoff2, design, order, ripple_db, attenuation_db, zero_phase, taps, scale, \
                     max_lag, remove_mean, mode, harmonics, plot, overlap, scaling, db, wavelet, \
                     period_min, period_max, significance, wavelet_order, level, threshold, \
                     f_min, f_max, n_freq."
                ));
            }
        }
        Ok(())
    }

    /// The filter band in the library's form.
    pub fn filter_band(&self) -> Band {
        match self.band {
            BandKind::Lowpass => Band::Lowpass(self.cutoff),
            BandKind::Highpass => Band::Highpass(self.cutoff),
            BandKind::Bandpass => Band::Bandpass(self.cutoff, self.cutoff2),
            BandKind::Bandstop => Band::Bandstop(self.cutoff, self.cutoff2),
        }
    }

    /// The IIR family in the library's form.
    pub fn iir_kind(&self) -> IirKind {
        match self.design {
            IirDesign::Butterworth => IirKind::Butterworth,
            IirDesign::Chebyshev1 => IirKind::Chebyshev1 {
                ripple_db: self.ripple_db,
            },
            IirDesign::Chebyshev2 => IirKind::Chebyshev2 {
                attenuation_db: self.attenuation_db,
            },
            IirDesign::Elliptic => IirKind::Elliptic {
                ripple_db: self.ripple_db,
                attenuation_db: self.attenuation_db,
            },
            IirDesign::Bessel => IirKind::Bessel {
                norm: novaplot_analysis::signal::BesselNorm::Phase,
            },
        }
    }

    /// Half width of the window's main lobe in bins, for SNR/THD.
    fn half_width(&self) -> usize {
        match self.window {
            Window::Rectangular => 1,
            Window::Blackman => 3,
            Window::BlackmanHarris => 4,
            Window::FlatTop => 5,
            _ => 2,
        }
    }

    /// The filter in words, for column comments and messages.
    fn describe_filter(&self, op: SignalOp) -> String {
        let band = if self.band.two_edges() {
            format!("{} {} … {}", self.band.label(), self.cutoff, self.cutoff2)
        } else {
            format!("{} {}", self.band.label(), self.cutoff)
        };
        let phase = if self.zero_phase {
            "zero phase"
        } else {
            "causal"
        };
        match op {
            SignalOp::FftFilter if self.order == 0 => format!("FFT filter, ideal {band}"),
            SignalOp::FftFilter => {
                format!("FFT filter, Butterworth-shaped order {} {band}", self.order)
            }
            SignalOp::IirFilter => format!(
                "IIR {} order {} {band}, {phase}",
                self.design.label(),
                self.order
            ),
            _ => format!(
                "FIR {} taps, {} window, {band}, {phase}",
                self.taps,
                window_id(self.window)
            ),
        }
    }
}

/// A signal operation to run: which operation on which columns of which sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalSpec {
    /// Index of the source sheet.
    pub book: usize,
    /// The operation.
    pub op: SignalOp,
    /// The signal column.
    pub y: usize,
    /// The X (time) column; `None`: the nearest X column to the left of `y`, else row numbers.
    pub x: Option<usize>,
    /// Second signal (cross-correlation, convolution); same X.
    pub y2: Option<usize>,
    /// Options.
    pub options: SignalOptions,
}

impl SignalSpec {
    /// Operation `op` on column `y` of sheet `book` with default options.
    pub fn new(book: usize, op: SignalOp, y: usize) -> Self {
        Self {
            book,
            op,
            y,
            x: None,
            y2: None,
            options: SignalOptions::default(),
        }
    }
}

/// What [`Session::run_signal`] made.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalOutcome {
    /// The new sheet (spectrum, correlation, convolution, SNR report).
    pub sheet: Option<usize>,
    /// The new column in the source sheet (filters).
    pub column: Option<usize>,
    /// The new graph.
    pub graph: Option<usize>,
    /// Key results by name (`snr_db`, `peak_lag`, `segments`, …).
    pub values: Vec<(String, f64)>,
    /// Status message.
    pub message: String,
}

/// An evenly sampled signal read from a sheet.
pub(crate) struct Series {
    /// X values (row numbers if there is no X column).
    pub x: Vec<f64>,
    /// Y values.
    pub y: Vec<f64>,
    /// Sampling interval.
    pub dt: f64,
    /// Units of X (empty if none).
    pub x_units: String,
}

/// Index of the last finite value + 1.
fn finite_len(v: &[f64]) -> usize {
    v.iter().rposition(|x| x.is_finite()).map_or(0, |i| i + 1)
}

fn col(wb: &Workbook, c: usize) -> OpResult<&Column> {
    wb.columns
        .get(c)
        .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
}

/// The column's values up to the last number, checked to be all finite.
fn signal_values(wb: &Workbook, c: usize) -> OpResult<Vec<f64>> {
    let column = col(wb, c)?;
    let mut v = column.analysis_values();
    v.truncate(finite_len(&v));
    if let Some(i) = v.iter().position(|x| !x.is_finite()) {
        return Err(format!(
            "Column {} has a missing or masked value in row {}; the signal tools need a value \
             in every row (interpolate or fill the gap first).",
            column.meta.short_name,
            i + 1
        ));
    }
    if v.len() < 2 {
        return Err(format!(
            "Column {} needs at least 2 numbers, it has {}.",
            column.meta.short_name,
            v.len()
        ));
    }
    Ok(v)
}

/// Reads the signal in column `y` of `wb` with its X column (`x`, else the designated one).
pub(crate) fn series(wb: &Workbook, y: usize, x: Option<usize>) -> OpResult<Series> {
    let ys = signal_values(wb, y)?;
    let n = ys.len();
    let xc = x.or_else(|| x_column(wb, y));
    let Some(xc) = xc else {
        return Ok(Series {
            x: (0..n).map(|i| i as f64).collect(),
            y: ys,
            dt: 1.0,
            x_units: String::new(),
        });
    };
    let column = col(wb, xc)?;
    let mut xs = column.analysis_values();
    xs.resize(n, f64::NAN);
    let name = &column.meta.short_name;
    if let Some(i) = xs.iter().position(|v| !v.is_finite()) {
        return Err(format!(
            "X column {name} has no number in row {} (the signal has {n} rows).",
            i + 1
        ));
    }
    let dt = (xs[n - 1] - xs[0]) / (n - 1) as f64;
    let uneven = xs
        .windows(2)
        .position(|w| ((w[1] - w[0]) - dt).abs() > 1e-4 * dt.abs());
    if dt <= 0.0 || uneven.is_some() {
        return Err(format!(
            "X column {name} is not evenly spaced and increasing (row {}); the signal tools \
             need a regular grid. Interpolate the data onto an even X first (Analysis → \
             Interpolate onto this X).",
            uneven.map_or(2, |i| i + 2)
        ));
    }
    Ok(Series {
        x: xs,
        y: ys,
        dt,
        x_units: x_units(column),
    })
}

/// The units of X column `column` for frequencies: its units, or seconds for a date/time
/// column without units (its values are seconds since 1970).
pub(crate) fn x_units(column: &Column) -> String {
    if column.meta.units.trim().is_empty()
        && column.data_type() == novaplot_data::DataType::DateTime
    {
        "s".into()
    } else {
        column.meta.units.clone()
    }
}

fn se(op: SignalOp) -> impl Fn(SignalError) -> String {
    move |e| format!("{} failed: {e}.", op.label())
}

/// Units of a frequency for X in `x_units` (Hz for seconds).
fn frequency_units(x_units: &str) -> String {
    match x_units.trim() {
        "s" => "Hz".into(),
        "ms" => "kHz".into(),
        "" => "1/sample".into(),
        u => format!("1/{u}"),
    }
}

/// A plain data column with long name, units, role and comment.
pub(crate) fn data_column(
    i: usize,
    name: &str,
    units: &str,
    role: ColumnRole,
    comment: &str,
    values: Vec<f64>,
) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        short_name: novaplot_io::csv::short_name(i),
        long_name: name.into(),
        units: units.into(),
        comments: comment.into(),
        role,
        ..ColumnMeta::default()
    })
}

impl Session {
    /// Plots column `y` (against the designated X) of sheet `sheet` as lines in a new graph,
    /// with a logarithmic Y axis if `log_y`. Returns the graph.
    pub(crate) fn plot_result(&mut self, sheet: usize, y: usize, log_y: bool) -> OpResult<usize> {
        let sel = PlotSelection {
            sheet,
            ys: vec![y],
            x: XAssign::Designated,
        };
        let placed = self.plot_selection(
            &[sel],
            &PlotRequest::new(PlotKind::Line, PlotTarget::NewGraph),
        )?;
        let g = placed.graph;
        // Named after the result column, so the object tree says what the curve shows.
        let name = self.project.workbooks[sheet].columns[y]
            .meta
            .display_name()
            .to_owned();
        self.transact("Result plot", None, |s| {
            let l = &mut s.project.graphs[g].layers[0];
            if let Some(p) = l.plots.first_mut() {
                p.name = name;
            }
            if log_y {
                l.axes.left.scale = Scale::Log10;
            }
            Ok(())
        })?;
        Ok(g)
    }

    /// The first (graph, layer) with a plot of column `y` (short name) of sheet `book`.
    pub(crate) fn layer_plotting(&self, book: usize, y: &str) -> Option<(usize, usize)> {
        let name = &self.project.workbooks.get(book)?.name;
        self.project
            .graphs
            .iter()
            .enumerate()
            .find_map(|(g, graph)| {
                graph.layers.iter().enumerate().find_map(|(l, layer)| {
                    layer
                        .plots
                        .iter()
                        .any(|p| &p.source == name && p.y_column == y)
                        .then_some((g, l))
                })
            })
    }

    /// Adds `plot` to layer `layer` of graph `graph` as one undo step.
    pub(crate) fn add_plot_to(&mut self, graph: usize, layer: usize, plot: Plot) -> OpResult<()> {
        self.transact("Add plot", None, |s| {
            s.project.graphs[graph].layers[layer].plots.push(plot);
            Ok(())
        })
    }

    /// Runs the signal operation of `spec` as one undo step (see the module documentation)
    /// and returns what it made. Fails, changing nothing, for unsuitable data or options.
    ///
    /// Every operation runs through the operation interface (`signal.filter`, `signal.fft`,
    /// …), so its result is recorded and can be run again.
    pub fn run_signal(&mut self, spec: &SignalSpec) -> OpResult<SignalOutcome> {
        let op = spec.op;
        let o = &spec.options;
        let wb = self.workbook(spec.book)?;
        let short = |c: usize| col(wb, c).map(|c| c.meta.short_name.clone());
        let y_short = short(spec.y)?;
        let mut columns = vec![y_short.clone()];
        if matches!(op, SignalOp::Correlate | SignalOp::Convolve)
            && let Some(c) = spec.y2
        {
            columns.push(short(c)?);
        }
        let inputs = crate::operations::Inputs {
            sheet: wb.doc.id,
            columns,
            x: spec.x.map(short).transpose()?,
            range: None,
        };
        let src = format!("{}!{y_short}", wb.name);

        if op.is_filter() {
            let options = crate::operations::FilterOptions::from_signal(op, o);
            let options = serde_json::to_value(options).map_err(|e| e.to_string())?;
            let out = self.run_operation("signal.filter", inputs, options)?;
            return Ok(SignalOutcome {
                sheet: None,
                column: Some(out.columns[0]),
                graph: None,
                values: Vec::new(),
                message: out.message,
            });
        }

        let graphs = self.project.graphs.len();
        let (out, values, conclusion) = self.run_signal_operation(op, inputs, o)?;
        let graph = (self.project.graphs.len() > graphs).then(|| self.project.graphs.len() - 1);
        let label = op.label();
        let Some(&sheet) = out.sheets.first() else {
            return Ok(SignalOutcome {
                sheet: None,
                column: out.columns.first().copied(),
                graph,
                values,
                message: out.message,
            });
        };
        let name = &self.project.workbooks[sheet].name;
        let mut message = format!("{label} of {src} in {name}.");
        if !conclusion.is_empty() {
            message.push(' ');
            message.push_str(&conclusion);
        }
        if let Some(g) = graph
            && op != SignalOp::LombScargle
        {
            message.push_str(&format!(" Plotted in {}.", self.project.graphs[g].name));
        }
        Ok(SignalOutcome {
            sheet: Some(sheet),
            column: None,
            graph,
            values,
            message,
        })
    }
}

/// What a signal operation computed, before it goes into the project: a result sheet, or new
/// columns after the signal.
pub(crate) struct SignalResult {
    /// Columns of the result sheet (empty for operations that add columns).
    pub sheet: Vec<Column>,
    /// Information of the result sheet.
    pub metadata: Vec<(String, String)>,
    /// New columns after the signal (wavelet denoise, Hilbert), without short names.
    pub columns: Vec<Column>,
    /// Key results by name (`snr_db`, `peak_lag`, `segments`, …).
    pub values: Vec<(String, f64)>,
    /// The result in words: the conclusion of a sheet, or what the new columns hold.
    pub conclusion: String,
}

/// Computes signal operation `op` (not a filter) on column `y` of `wb` (second signal `y2`,
/// X column `x`) with options `o`, without changing anything.
pub(crate) fn compute_signal(
    wb: &Workbook,
    op: SignalOp,
    y: usize,
    y2: Option<usize>,
    x: Option<usize>,
    o: &SignalOptions,
) -> OpResult<SignalResult> {
    if op.is_time_frequency() {
        return crate::tf_ops::compute_time_frequency(wb, op, y, x, o, &Default::default());
    }
    if op.is_filter() {
        return Err(format!(
            "{} runs as the operation signal.filter.",
            op.label()
        ));
    }
    {
        let s = series(wb, y, x)?;
        let source = col(wb, y)?;
        let y_short = source.meta.short_name.clone();
        let y_units = source.meta.units.clone();
        let f_units = frequency_units(&s.x_units);
        let fs = 1.0 / s.dt;
        let second = match y2 {
            Some(c) => Some((signal_values(wb, c)?, col(wb, c)?.meta.short_name.clone())),
            None => None,
        };
        let src = format!("{}!{y_short}", wb.name);
        let label = op.label();
        let mut values = Vec::new();
        let mut meta = vec![
            ("source".to_owned(), src.clone()),
            ("analysis".to_owned(), label.to_owned()),
        ];
        let se = se(op);

        let (columns, conclusion) = match op {
            SignalOp::Fft => {
                let opts = SpectrumOptions {
                    window: o.window,
                    detrend: o.detrend,
                    phase_unit: novaplot_analysis::signal::PhaseUnit::Degrees,
                    ..SpectrumOptions::default()
                };
                let sp = spectrum(Some(&s.x), &s.y, &opts).map_err(se)?;
                values.push(("resolution".into(), sp.resolution));
                let k = (1..sp.amplitude.len())
                    .max_by(|&i, &j| sp.amplitude[i].total_cmp(&sp.amplitude[j]))
                    .unwrap_or(0);
                values.push(("peak_frequency".into(), sp.frequency[k]));
                values.push(("peak_amplitude".into(), sp.amplitude[k]));
                meta.push(("window".into(), window_id(o.window).into()));
                let sq = if y_units.is_empty() {
                    String::new()
                } else {
                    format!("({y_units})²")
                };
                let c = format!("{} window, one-sided", window_id(o.window));
                (
                    vec![
                        data_column(0, "Frequency", &f_units, ColumnRole::X, &c, sp.frequency),
                        data_column(1, "Amplitude", &y_units, ColumnRole::Y, &c, sp.amplitude),
                        data_column(2, "Phase", "°", ColumnRole::Y, &c, sp.phase),
                        data_column(
                            3,
                            "Power",
                            &sq,
                            ColumnRole::Y,
                            "mean square amplitude",
                            sp.power,
                        ),
                        data_column(4, "Power (dB)", "dB", ColumnRole::Y, &c, sp.db),
                    ],
                    format!(
                        "Largest peak at {} {f_units} with amplitude {}.",
                        crate::fitting::fmt(values[1].1),
                        crate::fitting::fmt(values[2].1)
                    ),
                )
            }
            SignalOp::Psd => {
                let opts = WelchOptions {
                    window: o.window,
                    segment_length: o.segment,
                    detrend: if o.detrend == Detrend::None {
                        Detrend::Mean
                    } else {
                        o.detrend
                    },
                    ..WelchOptions::default()
                };
                let p = welch(&s.y, fs, &opts).map_err(se)?;
                let df = p.frequency.get(1).copied().unwrap_or(0.0);
                let total: f64 = p.power.iter().sum::<f64>() * df;
                values.push(("segments".into(), p.segments as f64));
                values.push(("total_power".into(), total));
                meta.push(("window".into(), window_id(o.window).into()));
                meta.push(("segments".into(), p.segments.to_string()));
                let units = if y_units.is_empty() {
                    format!("1/({f_units})")
                } else {
                    format!("({y_units})²/{f_units}")
                };
                let c = format!("Welch, {} segments", p.segments);
                (
                    vec![
                        data_column(0, "Frequency", &f_units, ColumnRole::X, &c, p.frequency),
                        data_column(1, "PSD", &units, ColumnRole::Y, &c, p.power),
                    ],
                    format!(
                        "{} segments averaged; total power {}.",
                        p.segments,
                        crate::fitting::fmt(total)
                    ),
                )
            }
            SignalOp::Correlate => {
                let opts = XcorrOptions {
                    scale: o.scale,
                    max_lag: o.max_lag,
                    dt: s.dt,
                    remove_mean: o.remove_mean,
                };
                let y2 = second.as_ref().map(|(v, _)| v.as_slice());
                let r = xcorr(&s.y, y2, &opts).map_err(se)?;
                let peak = r.peak().ok_or("The correlation is empty.")?;
                values.push(("peak_lag".into(), peak.lag));
                values.push(("peak_value".into(), peak.value));
                let what = match &second {
                    Some((_, n)) => format!("cross-correlation of {y_short} and {n}"),
                    None => format!("auto-correlation of {y_short}"),
                };
                meta.push(("input".into(), what.clone()));
                (
                    vec![
                        data_column(0, "Lag", &s.x_units, ColumnRole::X, &what, r.lag),
                        data_column(1, "Correlation", "", ColumnRole::Y, &what, r.value),
                    ],
                    format!(
                        "Maximum {} at lag {}{}.",
                        crate::fitting::fmt(peak.value),
                        crate::fitting::fmt(peak.lag),
                        if s.x_units.is_empty() {
                            String::new()
                        } else {
                            format!(" {}", s.x_units)
                        }
                    ),
                )
            }
            SignalOp::Convolve => {
                let (b, n2) = second
                    .as_ref()
                    .ok_or("Convolution needs a second column.")?;
                let r = convolve(&s.y, b, o.mode, ConvolveMethod::Auto).map_err(se)?;
                let what = format!("{y_short} * {n2}");
                meta.push(("input".into(), what.clone()));
                values.push(("length".into(), r.len() as f64));
                (
                    vec![
                        data_column(
                            0,
                            "Sample",
                            "",
                            ColumnRole::X,
                            &what,
                            (0..r.len()).map(|i| i as f64).collect(),
                        ),
                        data_column(1, "Convolution", "", ColumnRole::Y, &what, r),
                    ],
                    String::new(),
                )
            }
            _ => {
                // SNR/THD from the windowed power spectral density (with 1-bin sums the
                // window's ENBW cancels in the ratios).
                let opts = SpectrumOptions {
                    window: o.window,
                    power: PowerScaling::Density,
                    ..SpectrumOptions::default()
                };
                let sp = spectrum(Some(&s.x), &s.y, &opts).map_err(&se)?;
                let hw = o.half_width();
                let r = snr(
                    &sp.frequency,
                    &sp.power,
                    &SnrOptions {
                        signal: SignalBand::Dominant,
                        half_width: hw,
                        exclude_dc: true,
                        exclude_harmonics: o.harmonics,
                    },
                )
                .map_err(&se)?;
                let d = thd(&sp.frequency, &sp.power, o.harmonics.max(1), hw).map_err(se)?;
                let rows = [
                    (
                        format!("Signal frequency ({f_units})"),
                        r.frequency,
                        "frequency",
                    ),
                    ("Signal power".into(), r.signal_power, "signal_power"),
                    ("Noise power".into(), r.noise_power, "noise_power"),
                    ("SNR (dB)".into(), r.snr_db, "snr_db"),
                    ("Harmonic power".into(), d.harmonic_power, "harmonic_power"),
                    ("THD (dB)".into(), d.db, "thd_db"),
                    ("THD (%)".into(), 100.0 * d.ratio, "thd_percent"),
                ];
                let mut t = ReportTable::new("SNR and THD");
                t.text("Quantity", rows.iter().map(|r| r.0.clone()));
                t.num("Value", rows.iter().map(|r| r.1));
                values.extend(rows.iter().map(|r| (r.2.to_owned(), r.1)));
                meta.push(("window".into(), window_id(o.window).into()));
                let conclusion = format!(
                    "Tone at {} {f_units}: SNR = {} dB, THD = {} dB ({} harmonics).",
                    crate::fitting::fmt(r.frequency),
                    crate::fitting::fmt(r.snr_db),
                    crate::fitting::fmt(d.db),
                    o.harmonics.max(1)
                );
                (tables_to_columns(&[t], &conclusion), conclusion)
            }
        };
        if !conclusion.is_empty() {
            meta.push(("conclusion".into(), conclusion.clone()));
        }
        Ok(SignalResult {
            sheet: columns,
            metadata: meta,
            columns: Vec::new(),
            values,
            conclusion,
        })
    }
}

/// Column `y` of `wb` filtered by filter operation `op` with options `o` (X: column `x`, else
/// the nearest X column to the left, else row numbers): the new column (without short name)
/// and a description of the filter.
pub(crate) fn filter_column(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
    op: SignalOp,
    o: &SignalOptions,
) -> OpResult<(Column, String)> {
    let s = series(wb, y, x)?;
    let source = col(wb, y)?;
    let y_name = source.meta.display_name().to_owned();
    let y_short = source.meta.short_name.clone();
    let y_units = source.meta.units.clone();
    let f_units = frequency_units(&s.x_units);
    let fs = 1.0 / s.dt;
    let se = se(op);
    let band = o.filter_band();
    let filtered = match op {
        SignalOp::FftFilter => {
            let shape = match o.order {
                0 => FftFilterShape::Ideal,
                n => FftFilterShape::Butterworth { order: n as u32 },
            };
            let opts = FftFilterOptions {
                shape,
                ..FftFilterOptions::default()
            };
            novaplot_analysis::signal::fft_filter(&s.y, fs, band, &opts).map_err(se)?
        }
        SignalOp::IirFilter => {
            let sos = iirfilter(o.order, band, o.iir_kind(), fs)
                .and_then(|z| z.to_sos())
                .map_err(&se)?;
            if o.zero_phase {
                sosfiltfilt(&sos, &s.y, &FiltFiltOptions::default()).map_err(se)?
            } else {
                sosfilt(&sos, &s.y).map_err(se)?
            }
        }
        _ => {
            let h = firwin(o.taps, band, o.window, fs, true).map_err(&se)?;
            if o.zero_phase {
                filtfilt(&h, &[1.0], &s.y, &FiltFiltOptions::default()).map_err(se)?
            } else {
                lfilter(&h, &[1.0], &s.y).map_err(se)?
            }
        }
    };
    let what = o.describe_filter(op);
    let column = Column::from_f64(filtered).with_meta(ColumnMeta {
        long_name: format!("{y_name} {}", o.band.label()),
        units: y_units,
        comments: format!("{y_short} filtered: {what} (cut-offs in {f_units})"),
        role: ColumnRole::Y,
        ..ColumnMeta::default()
    });
    Ok((column, what))
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use crate::empty_workbook;
    use novaplot_analysis::signal::{IirKind, sosfiltfilt};

    use super::*;
    use crate::Project;

    /// 1 kHz sampling for 0.5 s: 1.0·sin(2π·50 t) + 0.3·sin(2π·120 t) + 0.01·cos(2π·200 t),
    /// plus a second column delayed by 7 samples.
    fn session() -> (Session, usize) {
        let n = 500;
        let t: Vec<f64> = (0..n).map(|i| i as f64 * 0.001).collect();
        let f = |t: f64| {
            (2.0 * PI * 50.0 * t).sin()
                + 0.3 * (2.0 * PI * 120.0 * t).sin()
                + 0.01 * (2.0 * PI * 200.0 * t).cos()
        };
        let y: Vec<f64> = t.iter().map(|&t| f(t)).collect();
        let y2: Vec<f64> = t.iter().map(|&t| f(t - 0.007)).collect();
        let mut wb = empty_workbook("Signal");
        wb.columns = vec![
            data_column(0, "Time", "s", ColumnRole::X, "", t),
            data_column(1, "Voltage", "V", ColumnRole::Y, "", y),
            data_column(2, "Delayed", "V", ColumnRole::Y, "", y2),
        ];
        let mut s = Session::new(Project::empty());
        let b = s.add_workbook(wb);
        (s, b)
    }

    fn values(s: &Session, sheet: usize, c: usize) -> Vec<f64> {
        s.project.workbooks[sheet].columns[c].analysis_values()
    }

    /// Runs `spec`; checks one undo step that removes everything again.
    fn run(s: &mut Session, spec: &SignalSpec) -> SignalOutcome {
        let before = s.project.clone();
        let steps = s.history.undo_steps();
        let out = s.run_signal(spec).unwrap();
        assert_eq!(s.history.undo_steps(), steps + 1, "one undo step");
        assert_eq!(s.history.undo_label(), Some(spec.op.label()));
        let after = s.project.clone();
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before);
        s.history.redo(&mut s.project);
        assert_eq!(s.project, after);
        out
    }

    #[test]
    fn fft_sheet_equals_the_library_spectrum_and_is_plotted_on_log_axes() {
        let (mut s, b) = session();
        let out = run(&mut s, &SignalSpec::new(b, SignalOp::Fft, 1));
        let sheet = out.sheet.unwrap();
        let wb = &s.project.workbooks[sheet];
        assert_eq!(wb.name, "[Signal]FFT1");
        assert_eq!(wb.columns[0].meta.units, "Hz");
        assert_eq!(wb.columns[0].meta.role, ColumnRole::X);
        let t = values(&s, b, 0);
        let y = values(&s, b, 1);
        let want = spectrum(
            Some(&t),
            &y,
            &SpectrumOptions {
                window: Window::Hann,
                phase_unit: novaplot_analysis::signal::PhaseUnit::Degrees,
                ..SpectrumOptions::default()
            },
        )
        .unwrap();
        assert_eq!(values(&s, sheet, 0), want.frequency);
        assert_eq!(values(&s, sheet, 1), want.amplitude);
        assert_eq!(values(&s, sheet, 2), want.phase);
        // 2 Hz bins: the 50 Hz tone of amplitude 1 reads 1 (Hann, tone on a bin).
        let peak = out.values.iter().find(|v| v.0 == "peak_frequency").unwrap();
        assert!((peak.1 - 50.0).abs() < 1e-9);
        let amp = out.values.iter().find(|v| v.0 == "peak_amplitude").unwrap();
        assert!((amp.1 - 1.0).abs() < 1e-9, "{}", amp.1);
        let g = &s.project.graphs[out.graph.unwrap()];
        assert_eq!(g.layers[0].axes.left.scale, Scale::Log10);
        // A second run numbers the sheet on.
        let out = s
            .run_signal(&SignalSpec {
                options: SignalOptions {
                    plot: false,
                    ..SignalOptions::default()
                },
                ..SignalSpec::new(b, SignalOp::Fft, 1)
            })
            .unwrap();
        assert_eq!(out.graph, None);
        assert_eq!(s.project.workbooks[out.sheet.unwrap()].name, "[Signal]FFT2");
    }

    #[test]
    fn psd_matches_welch_and_parseval() {
        let (mut s, b) = session();
        let mut spec = SignalSpec::new(b, SignalOp::Psd, 1);
        spec.options.set("segment", "100").unwrap();
        let out = run(&mut s, &spec);
        let sheet = out.sheet.unwrap();
        assert_eq!(s.project.workbooks[sheet].name, "[Signal]PSD1");
        assert_eq!(s.project.workbooks[sheet].columns[1].meta.units, "(V)²/Hz");
        let y = values(&s, b, 1);
        let want = welch(
            &y,
            1000.0,
            &WelchOptions {
                segment_length: Some(100),
                ..WelchOptions::default()
            },
        )
        .unwrap();
        assert_eq!(values(&s, sheet, 1), want.power);
        // Total power ≈ mean square: (1² + 0.3² + 0.01²)/2 = 0.54505 (Parseval).
        let total = out.values.iter().find(|v| v.0 == "total_power").unwrap().1;
        assert!((total - 0.54505).abs() < 0.01, "{total}");
    }

    #[test]
    fn filters_insert_the_library_result_next_to_the_source() {
        let (mut s, b) = session();
        let mut spec = SignalSpec::new(b, SignalOp::IirFilter, 1);
        spec.options.cutoff = 80.0;
        let out = run(&mut s, &spec);
        assert_eq!(out.column, Some(2));
        let col = &s.project.workbooks[b].columns[2];
        assert_eq!(col.meta.long_name, "Voltage low-pass");
        assert!(
            col.meta.comments.contains("Butterworth order 4"),
            "{}",
            col.meta.comments
        );
        let y = values(&s, b, 1);
        let sos = iirfilter(4, Band::Lowpass(80.0), IirKind::Butterworth, 1000.0)
            .unwrap()
            .to_sos()
            .unwrap();
        let want = sosfiltfilt(&sos, &y, &FiltFiltOptions::default()).unwrap();
        assert_eq!(values(&s, b, 2), want);

        // FIR high-pass and FFT band-stop.
        let mut fir = SignalSpec::new(b, SignalOp::FirFilter, 1);
        for (k, v) in [
            ("band", "highpass"),
            ("cutoff", "80"),
            ("taps", "51"),
            ("window", "hamming"),
        ] {
            fir.options.set(k, v).unwrap();
        }
        s.run_signal(&fir).unwrap();
        let h = firwin(51, Band::Highpass(80.0), Window::Hamming, 1000.0, true).unwrap();
        let want = filtfilt(&h, &[1.0], &y, &FiltFiltOptions::default()).unwrap();
        assert_eq!(values(&s, b, 2), want);
        let mut fft = SignalSpec::new(b, SignalOp::FftFilter, 1);
        fft.options.band = BandKind::Bandstop;
        fft.options.cutoff = 100.0;
        fft.options.cutoff2 = 140.0;
        fft.options.order = 0;
        s.run_signal(&fft).unwrap();
        let want = novaplot_analysis::signal::fft_filter(
            &y,
            1000.0,
            Band::Bandstop(100.0, 140.0),
            &FftFilterOptions::default(),
        )
        .unwrap();
        assert_eq!(values(&s, b, 2), want);
        // The 120 Hz tone is gone exactly (on a bin), the 50 Hz tone stays.
        let rest: f64 = y
            .iter()
            .zip(&want)
            .enumerate()
            .map(|(i, (a, f))| {
                let t = i as f64 * 0.001;
                (a - f - 0.3 * (2.0 * PI * 120.0 * t).sin()).abs()
            })
            .fold(0.0, f64::max);
        assert!(rest < 1e-9, "{rest}");
    }

    #[test]
    fn cross_correlation_finds_the_delay() {
        let (mut s, b) = session();
        let mut spec = SignalSpec::new(b, SignalOp::Correlate, 2);
        spec.y2 = Some(1);
        spec.options.max_lag = Some(20);
        let out = run(&mut s, &spec);
        let sheet = out.sheet.unwrap();
        assert_eq!(s.project.workbooks[sheet].name, "[Signal]Corr1");
        let (y, y2) = (values(&s, b, 1), values(&s, b, 2));
        let want = xcorr(
            &y2,
            Some(&y),
            &XcorrOptions {
                scale: XcorrScale::Coefficient,
                max_lag: Some(20),
                dt: 0.001,
                remove_mean: true,
            },
        )
        .unwrap();
        assert_eq!(values(&s, sheet, 1), want.value);
        let lag = out.values.iter().find(|v| v.0 == "peak_lag").unwrap().1;
        assert!((lag - 0.007).abs() < 2e-4, "{lag}");
        assert_eq!(
            s.project.graphs[out.graph.unwrap()].layers[0]
                .axes
                .left
                .scale,
            Scale::Linear
        );
    }

    #[test]
    fn convolution_and_snr_reports() {
        let (mut s, b) = session();
        let mut spec = SignalSpec::new(b, SignalOp::Convolve, 1);
        spec.y2 = Some(2);
        spec.options.mode = ConvolveMode::Same;
        let out = run(&mut s, &spec);
        let sheet = out.sheet.unwrap();
        let (y, y2) = (values(&s, b, 1), values(&s, b, 2));
        let want = convolve(&y, &y2, ConvolveMode::Same, ConvolveMethod::Auto).unwrap();
        assert_eq!(values(&s, sheet, 1), want);
        spec.y2 = None;
        assert!(s.run_signal(&spec).unwrap_err().contains("second column"));

        let out = run(&mut s, &SignalSpec::new(b, SignalOp::Snr, 1));
        let sheet = out.sheet.unwrap();
        let wb = &s.project.workbooks[sheet];
        assert_eq!(wb.name, "[Signal]SNR1");
        assert_eq!(out.graph, None);
        let get = |k: &str| out.values.iter().find(|v| v.0 == k).unwrap().1;
        assert!((get("frequency") - 50.0).abs() < 1e-9);
        // The 120 Hz tone (power 0.3²/2) is not a harmonic of 50 Hz, so it is the noise; the
        // 200 Hz tone is the 4th harmonic and left out: SNR = 10·log10(0.5/0.045) = 10.46 dB.
        let want = 10.0 * (0.5 / 0.045_f64).log10();
        assert!((get("snr_db") - want).abs() < 0.01, "{}", get("snr_db"));
        // THD: the 4th harmonic (200 Hz) of amplitude 0.01: 20·log10(0.01) = −40 dB.
        assert!((get("thd_db") + 40.0).abs() < 0.01, "{}", get("thd_db"));
    }

    #[test]
    fn bad_input_is_refused_without_changes() {
        let (mut s, b) = session();
        let before = s.project.clone();
        let mut spec = SignalSpec::new(b, SignalOp::IirFilter, 1);
        spec.options.cutoff = 700.0;
        let e = s.run_signal(&spec).unwrap_err();
        assert!(e.starts_with("IIR filter failed"), "{e}");
        // Uneven X.
        s.project.workbooks[b].columns[0] = data_column(
            0,
            "Time",
            "s",
            ColumnRole::X,
            "",
            (0..500).map(|i| (i * i) as f64).collect(),
        );
        let e = s
            .run_signal(&SignalSpec::new(b, SignalOp::Fft, 1))
            .unwrap_err();
        assert!(e.contains("evenly spaced"), "{e}");
        // A gap in the signal.
        s.project = before.clone();
        let mut v = values(&s, b, 1);
        v[10] = f64::NAN;
        s.project.workbooks[b].columns[1] = data_column(1, "V", "", ColumnRole::Y, "", v);
        let e = s
            .run_signal(&SignalSpec::new(b, SignalOp::Psd, 1))
            .unwrap_err();
        assert!(e.contains("row 11"), "{e}");
        s.project = before.clone();
        assert!(s.run_signal(&SignalSpec::new(b, SignalOp::Fft, 9)).is_err());
        assert_eq!(s.project, before);
        let mut o = SignalOptions::default();
        assert!(o.set("window", "triangle").unwrap_err().contains("hann"));
        assert!(o.set("speed", "1").unwrap_err().contains("Unknown option"));
        assert!(o.set("order", "x").is_err());
        assert_eq!(SignalOp::from_id("fir_filter"), Some(SignalOp::FirFilter));
    }

    #[test]
    fn row_numbers_without_x_column() {
        let mut wb = empty_workbook("NoX");
        wb.columns = vec![data_column(
            0,
            "y",
            "",
            ColumnRole::Y,
            "",
            (0..64)
                .map(|i| (2.0 * PI * 8.0 * i as f64 / 64.0).cos())
                .collect(),
        )];
        let mut s = Session::new(Project::empty());
        let b = s.add_workbook(wb);
        let mut spec = SignalSpec::new(b, SignalOp::Fft, 0);
        spec.options.window = Window::Rectangular;
        let out = s.run_signal(&spec).unwrap();
        let sheet = out.sheet.unwrap();
        assert_eq!(s.project.workbooks[sheet].columns[0].meta.units, "1/sample");
        let f = values(&s, sheet, 0);
        assert!((f[1] - 1.0 / 64.0).abs() < 1e-15);
        assert!((values(&s, sheet, 1)[8] - 1.0).abs() < 1e-12);
    }
}
