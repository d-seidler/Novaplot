//! Signal processing (SIG-02, SIG-07): FFT, windows, amplitude/power spectra, power spectral
//! density (periodogram, Welch), signal-to-noise ratio, total harmonic distortion and zoom FFT.
//! Digital filters (SIG-03): IIR design ([`iirfilter`], [`butter`], [`ellip`], …, notch/comb),
//! FIR design ([`firwin`]), filtering ([`sosfilt`], [`lfilter`], zero-phase [`sosfiltfilt`]),
//! frequency response ([`sosfreqz`]) and FFT filters ([`fft_filter`], [`fft_threshold`]).
//! Time–frequency analysis: short-time Fourier transform ([`stft`], [`istft`],
//! [`spectrogram`]), continuous wavelet transform ([`cwt`]), discrete wavelet transform
//! ([`wavedec`], [`waverec`], [`wavelet_denoise`]), analytic signal ([`hilbert`],
//! [`analytic_signal`]) and the Lomb–Scargle periodogram of uneven data ([`lombscargle`],
//! [`lomb_scargle`]).
//! Filter frequencies are in Hz with a sampling rate `fs`, as in scipy.
//!
//! # Conventions
//!
//! - Transforms follow numpy: [`fft`] is unnormalised, `X_k = Σ x_n e^{-2πi kn/N}`, and [`ifft`]
//!   divides by N. Any length works, not only powers of two.
//! - Frequencies are in cycles per x unit (Hz for seconds), laid out like `numpy.fft.fftfreq`.
//! - Windows follow `scipy.signal.get_window`; spectral analysis uses the periodic variant.
//! - The FFT tools need evenly spaced x. Uneven data fails with [`SignalError::UnevenSpacing`];
//!   interpolate it onto an even grid first ([`crate::calculus::interpolate`]).
//!
//! The building blocks ([`fft`], [`window`], [`detrend`], [`czt`]) are public so filters and
//! correlation can reuse them.

mod correlation;
mod cwt;
mod dwt;
mod elliptic;
mod fft;
mod fft_filter;
mod filter_design;
mod filtering;
mod fir;
mod freqz;
mod hilbert;
mod lombscargle;
mod psd;
mod snr;
mod spectrum;
mod stft;
mod windows;
mod zoom;

use std::fmt;

pub use correlation::{
    Coherence, ConvolveMethod, ConvolveMode, Csd, PolyDivision, Xcorr, XcorrOptions, XcorrPeak,
    XcorrScale, coherence, convolve, correlate, correlation_lags, csd, deconvolve, deconvolve_fft,
    time_delay, xcorr,
};
pub use cwt::{Cwt, CwtOptions, CwtSignificance, CwtWavelet, cwt, cwt_with_progress};
pub use dwt::{
    Daubechies, Denoised, DwtMode, MAX_DAUBECHIES_ORDER, ThresholdKind, dwt, dwt_max_level, idwt,
    threshold, wavedec, wavelet_denoise, waverec,
};
pub use elliptic::{ellipj, ellipk, ellipkm1};
pub use fft::{fft, fft_freq, fft_shift, ifft, ifft_shift, irfft, rfft, rfft_freq};
pub use fft_filter::{
    FftEdgeOptions, FftFilterOptions, FftFilterShape, Threshold, fft_filter, fft_threshold,
};
pub use filter_design::{
    Band, BesselNorm, CombKind, IirKind, MAX_BESSEL_ORDER, MAX_IIR_ORDER, Zpk, bessel, butter,
    cheby1, cheby2, ellip, iircomb, iirfilter, iirnotch, iirpeak, sos_to_ba,
};
pub use filtering::{
    FiltFiltOptions, PadType, filtfilt, lfilter, lfilter_with_state, lfilter_zi, sosfilt,
    sosfilt_with_state, sosfilt_zi, sosfiltfilt,
};
pub use fir::{firwin, kaiser_atten, kaiser_beta, kaiserord};
pub use freqz::{
    FrequencyResponse, freqz, freqz_at, group_delay, magnitude_db, phase, sos_group_delay,
    sosfreqz, sosfreqz_at,
};
pub use hilbert::{AnalyticSignal, analytic_signal, hilbert};
pub use lombscargle::{LombScargle, LombScargleOptions, lomb_scargle, lombscargle};
pub use psd::{Average, PeriodogramOptions, Psd, PsdScaling, WelchOptions, periodogram, welch};
pub use rustfft::num_complex::Complex64;
pub use snr::{SignalBand, SnrOptions, SnrResult, ThdResult, snr, thd};
pub use spectrum::{
    Detrend, PhaseUnit, PowerScaling, Sides, Spectrum, SpectrumOptions, detrend, spectrum,
    unwrap_phase,
};
pub use stft::{
    Istft, IstftOptions, Spectrogram, SpectrogramOptions, Stft, StftBoundary, StftOptions, istft,
    spectrogram, stft,
};
pub use windows::{Window, WindowSymmetry, coherent_gain, enbw, incoherent_gain, window};
pub use zoom::{ZoomSpectrum, czt, zoom_fft};

/// Why a signal-processing function rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum SignalError {
    /// The caller cancelled the computation.
    Cancelled,
    /// A parameter is out of range; the text names it and the allowed range.
    InvalidParameter(String),
    /// The method needs more data points than given.
    TooFewPoints {
        /// Points needed.
        needed: usize,
        /// Points given.
        got: usize,
    },
    /// x and y have different lengths.
    LengthMismatch {
        /// Length of x.
        x: usize,
        /// Length of y.
        y: usize,
    },
    /// The x values are not evenly spaced (or not increasing); the FFT needs a uniform grid.
    UnevenSpacing {
        /// First row whose step differs from the average step.
        index: usize,
    },
    /// A value is NaN or ±∞; the FFT cannot skip points.
    NonFinite {
        /// Row of the first such value.
        index: usize,
    },
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Cancelled."),
            SignalError::InvalidParameter(msg) => f.write_str(msg),
            SignalError::TooFewPoints { needed, got } => {
                write!(f, "need at least {needed} data points, got {got}")
            }
            SignalError::LengthMismatch { x, y } => {
                write!(f, "x has {x} values but y has {y}")
            }
            SignalError::UnevenSpacing { index } => write!(
                f,
                "x is not evenly spaced and increasing (at row {index}); \
                 interpolate the data onto an even grid first"
            ),
            SignalError::NonFinite { index } => {
                write!(f, "missing or infinite value at row {index}")
            }
        }
    }
}

impl std::error::Error for SignalError {}

/// Relative tolerance on the x step for "evenly spaced" (values read from text files are often
/// rounded to a few digits).
const SPACING_TOL: f64 = 1e-4;

/// Sampling interval of `x`, or an error if x is not finite, increasing and evenly spaced.
fn sampling_interval(x: &[f64]) -> Result<f64, SignalError> {
    if let Some(index) = x.iter().position(|v| !v.is_finite()) {
        return Err(SignalError::NonFinite { index });
    }
    if x.len() < 2 {
        return Err(SignalError::TooFewPoints {
            needed: 2,
            got: x.len(),
        });
    }
    let dt = (x[x.len() - 1] - x[0]) / (x.len() - 1) as f64;
    if dt <= 0.0 {
        return Err(SignalError::UnevenSpacing { index: 1 });
    }
    match x
        .windows(2)
        .position(|w| ((w[1] - w[0]) - dt).abs() > SPACING_TOL * dt)
    {
        Some(i) => Err(SignalError::UnevenSpacing { index: i + 1 }),
        None => Ok(dt),
    }
}

/// Fails if a value of `y` is NaN or ±∞.
fn check_finite(y: &[f64]) -> Result<(), SignalError> {
    match y.iter().position(|v| !v.is_finite()) {
        Some(index) => Err(SignalError::NonFinite { index }),
        None => Ok(()),
    }
}

/// Fails unless `v` is finite and > 0.
fn check_positive(name: &str, v: f64) -> Result<(), SignalError> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(SignalError::InvalidParameter(format!(
            "{name} must be a positive number, got {v}"
        )))
    }
}

#[cfg(test)]
fn assert_close(got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let ok = (g.is_nan() && w.is_nan()) || (g - w).abs() <= tol * w.abs().max(1.0);
        assert!(ok, "index {i}: {g} ≠ {w}\n got {got:?}\nwant {want:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_interval_checks_grid() {
        assert!((sampling_interval(&[0.0, 0.1, 0.2, 0.3]).unwrap() - 0.1).abs() < 1e-15);
        assert_eq!(
            sampling_interval(&[0.0, 0.1, 0.25, 0.3]),
            Err(SignalError::UnevenSpacing { index: 2 })
        );
        assert_eq!(
            sampling_interval(&[0.3, 0.2, 0.1]),
            Err(SignalError::UnevenSpacing { index: 1 })
        );
        assert_eq!(
            sampling_interval(&[0.0, f64::NAN]),
            Err(SignalError::NonFinite { index: 1 })
        );
        assert!(matches!(
            sampling_interval(&[1.0]),
            Err(SignalError::TooFewPoints { .. })
        ));
        let msg = SignalError::UnevenSpacing { index: 2 }.to_string();
        assert!(msg.contains("interpolate"), "{msg}");
    }
}
