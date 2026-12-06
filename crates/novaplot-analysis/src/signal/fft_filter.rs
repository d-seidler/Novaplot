//! Frequency-domain filtering multiplies the spectrum by a zero-phase transfer function
//! or zeros small coefficients for threshold denoising.

use super::filtering::extend;
use super::{Band, Detrend, PadType, SignalError, check_finite, detrend, irfft, rfft, rfft_freq};

/// Transfer function of [`fft_filter`]. Both are real (zero phase).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FftFilterShape {
    /// Ideal (rectangular) response: gain 1 in the pass band (cutoffs included), 0 elsewhere.
    /// Sharpest, but rings (Gibbs) near steps in the data.
    #[default]
    Ideal,
    /// Butterworth-shaped magnitude `1/√(1 + Ω^{2n})` (−3 dB at the cutoffs) with the analog
    /// band transformations `Ω = f/fc` (low-pass), `fc/f` (high-pass),
    /// `(f² − f₀²)/(f·B)` (band-pass, f₀² = f_lo·f_hi, B = f_hi − f_lo) and its inverse
    /// (band-stop). Smooth roll-off, less ringing.
    Butterworth {
        /// Order n ≥ 1; higher is steeper.
        order: u32,
    },
}

/// Treatment of the data ends before the FFT, shared by [`fft_filter`] and [`fft_threshold`].
/// By default, the data are neither detrended nor padded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FftEdgeOptions {
    /// Trend removed before filtering. It is added back multiplied by the filter's gain at
    /// 0 Hz (so a low-pass keeps the trend and a high-pass removes it).
    pub detrend: Detrend,
    /// Extension at both ends so the implicitly periodic signal has no jump at the seam.
    pub pad: PadType,
    /// Samples added at each end; `None` = half the data length. Must be below the data
    /// length for odd/even reflection.
    pub pad_len: Option<usize>,
}

impl Default for FftEdgeOptions {
    fn default() -> Self {
        FftEdgeOptions {
            detrend: Detrend::None,
            pad: PadType::None,
            pad_len: None,
        }
    }
}

/// Options for [`fft_filter`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FftFilterOptions {
    /// Transfer-function shape.
    pub shape: FftFilterShape,
    /// Detrending and padding.
    pub edges: FftEdgeOptions,
}

/// Which coefficients [`fft_threshold`] keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Threshold {
    /// Keep frequencies whose one-sided amplitude (`2|X_k|/N`, `|X_k|/N` at DC and Nyquist,
    /// N = transformed length) is at least this value, in data units.
    Amplitude(f64),
    /// Keep frequencies whose amplitude is at least this fraction (0…1) of the largest one.
    Relative(f64),
}

/// Gain of `band` with `shape` at frequency `f ≥ 0`.
fn gain(band: Band, shape: FftFilterShape, f: f64) -> f64 {
    match shape {
        FftFilterShape::Ideal => {
            let pass = match band {
                Band::Lowpass(fc) => f <= fc,
                Band::Highpass(fc) => f >= fc,
                Band::Bandpass(lo, hi) => f >= lo && f <= hi,
                Band::Bandstop(lo, hi) => f <= lo || f >= hi,
            };
            if pass { 1.0 } else { 0.0 }
        }
        FftFilterShape::Butterworth { order } => {
            if f == 0.0 {
                return if band.passes_dc() { 1.0 } else { 0.0 };
            }
            let n = 2 * order as i32;
            let lowpass = |omega: f64| 1.0 / (1.0 + omega.abs().powi(n)).sqrt();
            match band {
                Band::Lowpass(fc) => lowpass(f / fc),
                Band::Highpass(fc) => lowpass(fc / f),
                Band::Bandpass(lo, hi) => lowpass((f * f - lo * hi) / (f * (hi - lo))),
                Band::Bandstop(lo, hi) => {
                    let x = f * f - lo * hi;
                    if x == 0.0 {
                        0.0
                    } else {
                        lowpass(f * (hi - lo) / x)
                    }
                }
            }
        }
    }
}

/// Longest padding at each end, in multiples of the data length.
const MAX_PAD_FACTOR: usize = 10;

/// Validates `y`, removes the trend, pads; returns (prepared signal, trend, pad length).
fn prepare(y: &[f64], edges: &FftEdgeOptions) -> Result<(Vec<f64>, Vec<f64>, usize), SignalError> {
    check_finite(y)?;
    let n = y.len();
    if n < 2 {
        return Err(SignalError::TooFewPoints { needed: 2, got: n });
    }
    let residual = detrend(y, edges.detrend);
    let trend: Vec<f64> = y.iter().zip(&residual).map(|(a, b)| a - b).collect();
    let pad = match edges.pad {
        PadType::None => 0,
        _ => edges.pad_len.unwrap_or(n / 2),
    };
    if matches!(edges.pad, PadType::Odd | PadType::Even) && pad >= n {
        return Err(SignalError::InvalidParameter(format!(
            "reflection padding must be shorter than the data ({n} points), got {pad}"
        )));
    }
    // Constant padding has no natural limit; a huge length overflowed `2·pad` or exhausted
    // memory instead of failing.
    if pad > n.saturating_mul(MAX_PAD_FACTOR) {
        return Err(SignalError::InvalidParameter(format!(
            "padding may be at most {MAX_PAD_FACTOR} times the data length ({n} points), \
             got {pad}"
        )));
    }
    Ok((extend(&residual, pad, edges.pad), trend, pad))
}

/// `y` (sampled at `fs` Hz) filtered by multiplying its spectrum with a zero-phase transfer
/// function (low/high-pass, band-pass, band-block).
///
/// Steps: remove the trend, extend the ends ([`FftEdgeOptions`]), real FFT, multiply bin k at
/// frequency `f_k` by the gain of [`FftFilterShape`], inverse FFT, cut the padding off, add
/// the trend back times the gain at 0 Hz. Without padding the FFT treats the data as periodic,
/// so a jump between the last and the first value leaks into the result near both ends.
pub fn fft_filter(
    y: &[f64],
    fs: f64,
    band: Band,
    opts: &FftFilterOptions,
) -> Result<Vec<f64>, SignalError> {
    band.normalized(fs)?;
    if let FftFilterShape::Butterworth { order } = opts.shape
        && order == 0
    {
        return Err(SignalError::InvalidParameter(
            "Butterworth order must be at least 1".into(),
        ));
    }
    let (ext, trend, pad) = prepare(y, &opts.edges)?;
    let m = ext.len();
    let mut spec = rfft(&ext);
    let freqs = rfft_freq(m, 1.0 / fs);
    for (x, &f) in spec.iter_mut().zip(&freqs) {
        *x *= gain(band, opts.shape, f);
    }
    let out = irfft(&spec, m);
    let dc = gain(band, opts.shape, 0.0);
    Ok(out[pad..pad + y.len()]
        .iter()
        .zip(&trend)
        .map(|(v, t)| v + dc * t)
        .collect())
}

/// `y` denoised by zeroing all Fourier coefficients whose amplitude is below the
/// [`Threshold`]. The trend removed by `edges.detrend` is added back unchanged.
pub fn fft_threshold(
    y: &[f64],
    threshold: Threshold,
    edges: &FftEdgeOptions,
) -> Result<Vec<f64>, SignalError> {
    match threshold {
        Threshold::Amplitude(t) if !(t.is_finite() && t >= 0.0) => {
            return Err(SignalError::InvalidParameter(format!(
                "amplitude threshold must be a non-negative number, got {t}"
            )));
        }
        Threshold::Relative(r) if !(0.0..=1.0).contains(&r) => {
            return Err(SignalError::InvalidParameter(format!(
                "relative threshold must lie between 0 and 1, got {r}"
            )));
        }
        _ => {}
    }
    let (ext, trend, pad) = prepare(y, edges)?;
    let m = ext.len();
    let mut spec = rfft(&ext);
    let amp: Vec<f64> = spec
        .iter()
        .enumerate()
        .map(|(k, x)| {
            let edge = k == 0 || (m.is_multiple_of(2) && k == m / 2);
            x.norm() / m as f64 * if edge { 1.0 } else { 2.0 }
        })
        .collect();
    let limit = match threshold {
        Threshold::Amplitude(t) => t,
        Threshold::Relative(r) => r * amp.iter().cloned().fold(0.0, f64::max),
    };
    for (x, a) in spec.iter_mut().zip(&amp) {
        if *a < limit {
            *x = 0.0.into();
        }
    }
    let out = irfft(&spec, m);
    Ok(out[pad..pad + y.len()]
        .iter()
        .zip(&trend)
        .map(|(v, t)| v + t)
        .collect())
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::super::assert_close;
    use super::*;

    fn sine(n: usize, fs: f64, f: f64, amp: f64) -> Vec<f64> {
        (0..n)
            .map(|i| amp * (2.0 * PI * f * i as f64 / fs).sin())
            .collect()
    }

    fn add(a: &[f64], b: &[f64]) -> Vec<f64> {
        a.iter().zip(b).map(|(x, y)| x + y).collect()
    }

    #[test]
    fn ideal_filters_separate_bin_centred_tones() {
        // 1000 samples at 1 kHz: 10, 100 and 300 Hz are exact bins, so the ideal filters
        // separate them exactly.
        let (n, fs) = (1000, 1000.0);
        let lo = sine(n, fs, 10.0, 1.0);
        let mid = sine(n, fs, 100.0, 0.5);
        let hi = sine(n, fs, 300.0, 0.25);
        let x = add(&add(&lo, &mid), &hi);
        let opts = FftFilterOptions::default();
        let f = |band| fft_filter(&x, fs, band, &opts).unwrap();
        assert_close(&f(Band::Lowpass(50.0)), &lo, 1e-12);
        assert_close(&f(Band::Highpass(200.0)), &hi, 1e-12);
        assert_close(&f(Band::Bandpass(50.0, 200.0)), &mid, 1e-12);
        assert_close(&f(Band::Bandstop(50.0, 200.0)), &add(&lo, &hi), 1e-12);
        // Cutoffs on a bin are included in the pass band.
        assert_close(&f(Band::Lowpass(10.0)), &lo, 1e-12);
    }

    #[test]
    fn butterworth_shape_gains() {
        let shape = FftFilterShape::Butterworth { order: 3 };
        let half = 0.5f64.sqrt();
        assert!((gain(Band::Lowpass(10.0), shape, 10.0) - half).abs() < 1e-15);
        assert!((gain(Band::Highpass(10.0), shape, 10.0) - half).abs() < 1e-15);
        assert_eq!(gain(Band::Highpass(10.0), shape, 0.0), 0.0);
        for f in [10.0, 40.0] {
            assert!((gain(Band::Bandpass(10.0, 40.0), shape, f) - half).abs() < 1e-15);
            assert!((gain(Band::Bandstop(10.0, 40.0), shape, f) - half).abs() < 1e-15);
        }
        assert!((gain(Band::Bandpass(10.0, 40.0), shape, 20.0) - 1.0).abs() < 1e-15);
        assert_eq!(gain(Band::Bandstop(10.0, 40.0), shape, 20.0), 0.0);
        assert_eq!(gain(Band::Bandpass(10.0, 40.0), shape, 0.0), 0.0);
        assert_eq!(gain(Band::Bandstop(10.0, 40.0), shape, 0.0), 1.0);
        // Applied to a tone at an exact bin: amplitude × gain.
        let (n, fs) = (500, 500.0);
        let x = sine(n, fs, 20.0, 1.0);
        let opts = FftFilterOptions {
            shape,
            ..Default::default()
        };
        let y = fft_filter(&x, fs, Band::Lowpass(20.0), &opts).unwrap();
        assert_close(&y, &sine(n, fs, 20.0, half), 1e-12);
        let bad = FftFilterOptions {
            shape: FftFilterShape::Butterworth { order: 0 },
            ..Default::default()
        };
        assert!(fft_filter(&x, fs, Band::Lowpass(20.0), &bad).is_err());
        assert!(fft_filter(&x, fs, Band::Lowpass(300.0), &opts).is_err());
    }

    #[test]
    fn huge_constant_padding_is_rejected() {
        // 2·pad overflowed (debug panic) or the allocation exhausted memory.
        let x = sine(64, 100.0, 5.0, 1.0);
        for pad_len in [usize::MAX / 2 + 1, 1 << 40, 641] {
            let opts = FftFilterOptions {
                edges: FftEdgeOptions {
                    pad: PadType::Constant,
                    pad_len: Some(pad_len),
                    ..FftEdgeOptions::default()
                },
                ..FftFilterOptions::default()
            };
            assert!(fft_filter(&x, 100.0, Band::Lowpass(10.0), &opts).is_err());
            assert!(fft_threshold(&x, Threshold::Relative(0.1), &opts.edges).is_err());
        }
        // Up to ten data lengths is fine.
        let opts = FftFilterOptions {
            edges: FftEdgeOptions {
                pad: PadType::Constant,
                pad_len: Some(640),
                ..FftEdgeOptions::default()
            },
            ..FftFilterOptions::default()
        };
        assert_eq!(
            fft_filter(&x, 100.0, Band::Lowpass(10.0), &opts)
                .unwrap()
                .len(),
            64
        );
    }

    #[test]
    fn detrend_and_padding_reduce_edge_effects() {
        // A slow ramp plus fast noise, odd length. Without care the ramp's wrap-around jump
        // rings at both ends; detrending (trend added back for a low-pass) fixes that.
        let (n, fs) = (401, 100.0);
        let ramp: Vec<f64> = (0..n).map(|i| 0.01 * i as f64).collect();
        let x = add(&ramp, &sine(n, fs, 40.0, 0.2));
        let plain = fft_filter(&x, fs, Band::Lowpass(5.0), &FftFilterOptions::default()).unwrap();
        let err_plain = (plain[0] - ramp[0]).abs();
        let opts = FftFilterOptions {
            shape: FftFilterShape::Butterworth { order: 4 },
            edges: FftEdgeOptions {
                detrend: Detrend::Linear,
                pad: PadType::Odd,
                pad_len: None,
            },
        };
        let y = fft_filter(&x, fs, Band::Lowpass(5.0), &opts).unwrap();
        let err = (0..n).map(|i| (y[i] - ramp[i]).abs()).fold(0.0, f64::max);
        assert!(err_plain > 0.5, "{err_plain}");
        assert!(err < 0.01, "{err}");
        // A high-pass removes the trend entirely.
        let y = fft_filter(&x, fs, Band::Highpass(20.0), &opts).unwrap();
        let err = (20..n - 20)
            .map(|i| (y[i] - 0.2 * (2.0 * PI * 40.0 * i as f64 / fs).sin()).abs())
            .fold(0.0, f64::max);
        assert!(err < 0.01, "{err}");
        // Every pad type keeps the length; reflections must be shorter than the data.
        for pad in [PadType::Even, PadType::Constant, PadType::None] {
            let o = FftFilterOptions {
                edges: FftEdgeOptions {
                    pad,
                    pad_len: Some(50),
                    ..Default::default()
                },
                ..Default::default()
            };
            assert_eq!(fft_filter(&x, fs, Band::Lowpass(5.0), &o).unwrap().len(), n);
        }
        let o = FftFilterOptions {
            edges: FftEdgeOptions {
                pad: PadType::Odd,
                pad_len: Some(n),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(fft_filter(&x, fs, Band::Lowpass(5.0), &o).is_err());
        assert!(matches!(
            fft_filter(&[1.0], fs, Band::Lowpass(5.0), &FftFilterOptions::default()),
            Err(SignalError::TooFewPoints { .. })
        ));
    }

    #[test]
    fn threshold_denoising() {
        // Two strong tones at exact bins plus weak ones: thresholding keeps the strong ones.
        let (n, fs) = (256, 256.0);
        let strong = add(&sine(n, fs, 5.0, 1.0), &sine(n, fs, 17.0, 0.6));
        let weak = add(&sine(n, fs, 40.0, 0.05), &sine(n, fs, 90.0, 0.03));
        let x: Vec<f64> = add(&strong, &weak).iter().map(|v| v + 2.0).collect();
        let edges = FftEdgeOptions::default();
        let y = fft_threshold(&x, Threshold::Amplitude(0.1), &edges).unwrap();
        let want: Vec<f64> = strong.iter().map(|v| v + 2.0).collect();
        assert_close(&y, &want, 1e-12);
        // Relative: 0.45 × max amplitude (2.0 at DC) keeps the DC and the 1.0 tone only.
        let y = fft_threshold(&x, Threshold::Relative(0.45), &edges).unwrap();
        let want: Vec<f64> = sine(n, fs, 5.0, 1.0).iter().map(|v| v + 2.0).collect();
        assert_close(&y, &want, 1e-12);
        // Threshold 0 keeps everything; mean detrend keeps the offset out of the decision.
        let y = fft_threshold(&x, Threshold::Amplitude(0.0), &edges).unwrap();
        assert_close(&y, &x, 1e-12);
        let mean = FftEdgeOptions {
            detrend: Detrend::Mean,
            ..Default::default()
        };
        let y = fft_threshold(&x, Threshold::Relative(0.7), &mean).unwrap();
        assert_close(&y, &want, 1e-12);
        assert!(fft_threshold(&x, Threshold::Relative(1.5), &edges).is_err());
        assert!(fft_threshold(&x, Threshold::Amplitude(-1.0), &edges).is_err());
    }
}
